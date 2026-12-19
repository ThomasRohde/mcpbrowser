# Tests a local build with isolated WebView2 storage, settings, and MCP.
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\ternlet.exe'),
    [string[]]$Phases = @('smoke'),
    [int]$HoldSeconds = 0,
    [int]$HoldPreview = 0,
    [string]$PreviousExe,
    [switch]$Interactive
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$out = Join-Path $PSScriptRoot "output\living-$([Guid]::NewGuid().ToString('N').Substring(0,8))"
$profile = Join-Path $out 'Ternlet\Profiles\Default'
New-Item -ItemType Directory -Force $profile | Out-Null
$origin = 'http://127.0.0.1:4178'
$canvas = 'https://canvas.ternlet.invalid/'
$fixture=Start-Process -FilePath (Get-Command node.exe).Source -WindowStyle Hidden -WorkingDirectory $PSScriptRoot -ArgumentList @('fixture.mjs',('"' + $out + '"')) -PassThru
try {
$ready=Join-Path $out 'fixture.port'
$deadline=(Get-Date).AddSeconds(10)
while (!(Test-Path -LiteralPath $ready)) {
    if ($fixture.HasExited -or (Get-Date) -gt $deadline) {throw 'Failed to start loopback fixture'}
    Start-Sleep -Milliseconds 100
}
$local="http://127.0.0.1:$([int](Get-Content -LiteralPath $ready -Raw))"
$locked = $Phases -contains 'locked'
$approved = @($canvas.TrimEnd('/'),$origin)
$handoff = @($Phases | Where-Object { $_ -like 'handoff*' }).Count -gt 0
if ($handoff) { $approved += 'https://thomasrohde.github.io' }
$demo=$Phases -contains 'handoffPreview'
# The demo needs no other server. The published URL is fulfilled locally by
# the fixture, which attaches before any of these sample bookmarks are used.
if ($demo) { $origin='https://thomasrohde.github.io/ternlet' }
if (!$locked) { $approved += $local }
@{
    edgeImportDismissed=$true; restoreSession=$true; darkMode=$false
    approvedOrigins=$approved; autoApproveReadonly=(!$locked -and $Phases -notcontains 'conversation')
    autoUpdate=@{autoCheck=$false}; approvalTimeoutSecs=20
    agentAttentionSound=$false; agentAttentionTaskbar=$false
    selectedAgent='directApi'
    directApi=@{baseUrl="$local/v1";model='fixture';apiKey=''}
    bookmarks=@(
        @{id='coast';title='Coast archive';url="$origin/canvas/#example=tide";folder='Fieldwork';onBar=$true},
        @{id='market';title='Ferry model';url="$origin/canvas/#example=ferry";folder='Fieldwork';onBar=$true},
        @{id='signals';title='Signal lab';url="$origin/canvas/#example=waves";folder='Studio';onBar=$true}
    )
} | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8 -LiteralPath (Join-Path $profile 'settings.json')
$initial=@{
    tabs=@(
        @{url=$(if ($handoff) {"$local/visit"} else {$canvas});title='Ternlet Canvas'},
        @{url="$local/books";title='Harbor Books'},
        @{url=$(if ($demo) {"$local/visit"} else {"$origin/canvas/#example=ferry"});title='The island line'}
    )
    activeIndex=0
} | ConvertTo-Json -Depth 4
$initial | Set-Content -Encoding utf8 -LiteralPath (Join-Path $profile 'session.json')
foreach ($phase in $Phases) {
    $currentExe=$Exe
    if ($phase -eq 'handoffLegacySave') {
        $currentExe=(Resolve-Path -LiteralPath $PreviousExe).Path
        $archive=Join-Path $out 'previous.zip'
        git -C (Join-Path $PSScriptRoot '..\..') archive --format=zip --output=$archive v1.16.0 -- site/canvas
        if ($LASTEXITCODE) {throw 'The comparison needs the local v1.16.0 tag.'}
        Expand-Archive -LiteralPath $archive -DestinationPath (Join-Path $out 'previous')
    }
    if ($phase -eq 'handoffLegacyResume') {
        # Never restore the real website before interception is attached.
        $initial | Set-Content -Encoding utf8 -LiteralPath (Join-Path $profile 'session.json')
    }
    $listener=$null
    $renderer=$null
    $log = Join-Path $out "$phase.log"
    $errLog = Join-Path $out "$phase.err"
    $old = @{}
    foreach ($key in @('LOCALAPPDATA','APPDATA','RUST_LOG','WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS','WEBVIEW2_USER_DATA_FOLDER')) { $old[$key]=[Environment]::GetEnvironmentVariable($key) }
    try {
        $env:LOCALAPPDATA=$out
        $env:APPDATA=$out
        $env:RUST_LOG='info'
        $env:WEBVIEW2_USER_DATA_FOLDER=$null
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=0 --remote-debugging-address=127.0.0.1'
        if ($handoff) {
            # Keep even the InPrivate start page and unhandled asset requests local.
            $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS+=' --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE 127.0.0.1"'
        }
        $style=if ($Interactive) {'Normal'} else {'Hidden'}
        $app=Start-Process -FilePath $currentExe -WorkingDirectory $out -WindowStyle $style -RedirectStandardOutput $log -RedirectStandardError $errLog -PassThru
    } finally {
        foreach ($item in $old.GetEnumerator()) { [Environment]::SetEnvironmentVariable($item.Key,$item.Value) }
    }
    try {
        $deadline=(Get-Date).AddSeconds(35)
        do {
            Start-Sleep -Milliseconds 350
            if ($app.HasExited -or (Get-Date) -gt $deadline) {throw "Startup failed. See $out"}
            $data=(Get-Content -LiteralPath $log,$errLog -Raw) -join "`n"
            $file=Get-ChildItem -LiteralPath $out -Filter DevToolsActivePort -File -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
            if (!$file -or $file.LastWriteTimeUtc -lt $app.StartTime.ToUniversalTime()) {continue}
            $uiPort=[int](Get-Content -LiteralPath $file.FullName -First 1)
            $listener=Get-NetTCPConnection -LocalPort $uiPort -State Listen -ErrorAction SilentlyContinue
        } until ($listener -and $data -match 'stdio-bridge tcp://127\.0\.0\.1:(\d+)')
        $port=[int]$Matches[1]
        $hub=Get-NetTCPConnection -LocalPort $port -State Listen
        $child=Get-CimInstance Win32_Process -Filter "ProcessId=$($listener.OwningProcess)"
        if ($hub.OwningProcess -ne $app.Id -or $hub.LocalAddress -ne '127.0.0.1' -or
            $listener.LocalAddress -ne '127.0.0.1' -or $child.ParentProcessId -ne $app.Id -or $child.Name -ne 'msedgewebview2.exe') {
            throw "Test endpoints must belong to this isolated process (app $($app.Id), hub $($hub.OwningProcess), renderer parent $($child.ParentProcessId))"
        }
        $renderer=Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue
        $runFile=Join-Path $out 'living.json'
        @{exe=$currentExe;pid=$app.Id;directory=$out;port=$port;uiPort=$uiPort;local=$local;preview=$HoldPreview} | ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath $runFile
        Write-Output "$out $phase PID $($app.Id)"
        node (Join-Path $PSScriptRoot 'living.mjs') $phase $runFile
        if ($LASTEXITCODE) {throw "Failed $phase. See $out"}
        if ($HoldSeconds) { $null=$app.WaitForExit($HoldSeconds*1000) }
    } finally {
        if (!$app.HasExited) {
            $null=$app.CloseMainWindow()
            if (!$app.WaitForExit(6000)) { $app.Kill() }
        }
        if ($renderer -and !$renderer.HasExited -and !$renderer.WaitForExit(15000)) {throw "The isolated WebView2 process is still shutting down."}
    }
}
} finally {
    if (!$fixture.HasExited) { $fixture.Kill() }
}
