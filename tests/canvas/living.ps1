# Tests a local build with isolated WebView2 storage, settings, and MCP.
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\ternlet.exe'),
    [string[]]$Phases = @('smoke'),
    [int]$HoldSeconds = 0,
    [switch]$Interactive
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$out = Join-Path $PSScriptRoot "output\living-$([Guid]::NewGuid().ToString('N').Substring(0,8))"
$profile = Join-Path $out 'Ternlet\Profiles\Default'
New-Item -ItemType Directory -Force $profile | Out-Null
$origin = 'http://127.0.0.1:4178'
$canvas = 'https://canvas.ternlet.invalid/'
@{
    edgeImportDismissed=$true; restoreSession=$true; darkMode=$false
    approvedOrigins=@($canvas.TrimEnd('/'),$origin)
    autoUpdate=@{autoCheck=$false}; approvalTimeoutSecs=20
    agentAttentionSound=$false; agentAttentionTaskbar=$false
    selectedAgent='directApi'
    directApi=@{baseUrl='http://127.0.0.1:4197/v1';model='fixture';apiKey=''}
    bookmarks=@(
        @{id='coast';title='Coast archive';url="$origin/canvas/#example=tide";folder='Fieldwork';onBar=$true},
        @{id='market';title='Ferry model';url="$origin/canvas/#example=ferry";folder='Fieldwork';onBar=$true},
        @{id='signals';title='Signal lab';url="$origin/canvas/#example=waves";folder='Studio';onBar=$true}
    )
} | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8 -LiteralPath (Join-Path $profile 'settings.json')
@{
    tabs=@(
        @{url=$canvas;title='Ternlet Canvas'},
        @{url="$origin/canvas/#example=tide";title='Coast archive'},
        @{url="$origin/canvas/#example=ferry";title='The island line'}
    )
    activeIndex=0
} | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 -LiteralPath (Join-Path $profile 'session.json')
foreach ($phase in $Phases) {
    $log = Join-Path $out "$phase.log"
    $errLog = Join-Path $out "$phase.err"
    $old = @{}
    foreach ($key in @('LOCALAPPDATA','APPDATA','RUST_LOG','WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS')) { $old[$key]=[Environment]::GetEnvironmentVariable($key) }
    try {
        $env:LOCALAPPDATA=$out
        $env:APPDATA=$out
        $env:RUST_LOG='info'
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=0 --remote-debugging-address=127.0.0.1'
        $style=if ($Interactive) {'Normal'} else {'Hidden'}
        $app=Start-Process -FilePath $Exe -WorkingDirectory $out -WindowStyle $style -RedirectStandardOutput $log -RedirectStandardError $errLog -PassThru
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
            if (!$file) {continue}
            $uiPort=[int](Get-Content -LiteralPath $file.FullName -First 1)
            $listener=Get-NetTCPConnection -LocalPort $uiPort -State Listen -ErrorAction SilentlyContinue
        } until ($listener -and $data -match 'stdio-bridge tcp://127\.0\.0\.1:(\d+)')
        $port=[int]$Matches[1]
        $hub=Get-NetTCPConnection -LocalPort $port -State Listen
        $child=Get-CimInstance Win32_Process -Filter "ProcessId=$($listener.OwningProcess)"
        if ($hub.OwningProcess -ne $app.Id -or $hub.LocalAddress -ne '127.0.0.1' -or
            $listener.LocalAddress -ne '127.0.0.1' -or $child.ParentProcessId -ne $app.Id -or $child.Name -ne 'msedgewebview2.exe') {
            throw 'Test endpoints must belong to this isolated process'
        }
        @{exe=$Exe;pid=$app.Id;directory=$out;port=$port;uiPort=$uiPort} | ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath (Join-Path $PSScriptRoot 'output\living.json')
        Write-Output "$out $phase PID $($app.Id)"
        node (Join-Path $PSScriptRoot 'living.mjs') $phase
        if ($LASTEXITCODE) {throw "Failed $phase. See $out"}
        if ($HoldSeconds) { $null=$app.WaitForExit($HoldSeconds*1000) }
    } finally {
        if (!$app.HasExited) {
            $null=$app.CloseMainWindow()
            if (!$app.WaitForExit(6000)) { $app.Kill() }
        }
    }
}
