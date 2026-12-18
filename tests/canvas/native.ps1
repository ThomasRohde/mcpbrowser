# Windows integration test. Isolate storage, host permissions and last session.
param(
    [string] $Exe = (Join-Path $env:LOCALAPPDATA 'Programs\mcpbrowser\mcpbrowser.exe'),
    [switch] $KeepOpen,
    [switch] $Journey
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$origin = 'http://127.0.0.1:4178'
$url = "$origin/canvas/"
if ((Invoke-WebRequest -UseBasicParsing -Uri $url).Content -notmatch 'WebMCP Canvas') {
    throw 'Start the Canvas preview on port 4178 first.'
}
$out = Join-Path $PSScriptRoot "output\native-$([Guid]::NewGuid().ToString('N').Substring(0,8))"
$profile = Join-Path $out 'mcpbrowser\Profiles\Default'
New-Item -ItemType Directory -Force $profile | Out-Null
@{
    edgeImportDismissed = $true
    restoreSession = $true
    approvedOrigins = @($origin)
    autoUpdate = @{ autoCheck = $false }
    approvalTimeoutSecs = 12
    agentAttentionSound = $false
    agentAttentionTaskbar = $false
} | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 -LiteralPath (Join-Path $profile 'settings.json')
@{
    tabs = @(@{url = $url; title = 'Canvas integration test'})
    activeIndex = 0
} | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 -LiteralPath (Join-Path $profile 'session.json')
$log = Join-Path $out 'app.log'
$errLog = Join-Path $out 'app.err'
$envLocal = $env:LOCALAPPDATA
$envRoam = $env:APPDATA
$envLog = $env:RUST_LOG
$envArgs = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
try {
    $env:LOCALAPPDATA = $out
    $env:APPDATA = $out
    $env:RUST_LOG = "info"
    if ($Journey) {
        # A fresh profile and a dynamic loopback port only for the UI driver.
        # All agent discovery and calls continue to use the MCP stdio bridge.
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=0 --remote-debugging-address=127.0.0.1'
    }
    $app = Start-Process -FilePath $Exe -WorkingDirectory $out -WindowStyle Hidden -RedirectStandardOutput $log -RedirectStandardError $errLog -PassThru
} finally {
    $env:LOCALAPPDATA = $envLocal
    $env:APPDATA = $envRoam
    $env:RUST_LOG = $envLog
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $envArgs
}
try {
    $deadline = (Get-Date).AddSeconds(25)
    do {
        Start-Sleep -Milliseconds 250
        $data = (Get-Content -LiteralPath $log,$errLog -Raw) -join "`n"
        if ($app.HasExited -or (Get-Date) -gt $deadline) { throw "No hub started. Check $out" }
    } until ($data -match 'stdio-bridge tcp://127\.0\.0\.1:(\d+)')
    $port = [int]$Matches[1]
    $listener = Get-NetTCPConnection -LocalPort $port -State Listen
    if ($listener.OwningProcess -ne $app.Id -or $listener.LocalAddress -ne '127.0.0.1') { throw 'Unexpected hub owner' }
    $run = @{exe=$Exe; pid=$app.Id; port=$port; hash=(Get-FileHash -LiteralPath $Exe).Hash; directory=$out}
    if ($Journey) {
        $portFile = Get-ChildItem -LiteralPath $out -Filter DevToolsActivePort -File -Recurse | Select-Object -First 1
        if (!$portFile) {throw 'No WebView2 test endpoint in this isolated profile.'}
        $uiPort = [int](Get-Content -LiteralPath $portFile.FullName -First 1)
        $uiListener = Get-NetTCPConnection -LocalPort $uiPort -State Listen
        $child = Get-CimInstance Win32_Process -Filter "ProcessId=$($uiListener.OwningProcess)"
        if ($uiListener.LocalAddress -ne '127.0.0.1' -or $child.ParentProcessId -ne $app.Id -or $child.Name -ne 'msedgewebview2.exe') {
            throw 'Unexpected UI endpoint owner.'
        }
        $run.uiPort = $uiPort
    }
    $run | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'output\native.json') -Encoding utf8
    $run
    node (Join-Path $PSScriptRoot 'native.mjs') smoke
    if ($LASTEXITCODE) {throw 'WebView2 integration checks failed.'}
    if ($Journey) {
        node (Join-Path $PSScriptRoot 'native.mjs') journey
        if ($LASTEXITCODE) {throw 'WebView2 handoff failed.'}
        if (!$KeepOpen) {
            node (Join-Path $PSScriptRoot 'native.mjs') continue
            if ($LASTEXITCODE) {throw 'Continuing from the handoff failed.'}
        }
    }
    $passed = $true
} finally {
    if ((!$KeepOpen -or !$passed) -and !$app.HasExited) {
        $null = $app.CloseMainWindow()
        if (!$app.WaitForExit(5000)) { $app.Kill() }
    }
}
