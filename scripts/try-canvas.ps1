# Launch the worktree build in a separate, reusable playground. No install,
# native debugging port, personal profile, API key or package install needed.
[CmdletBinding()]
param(
    [switch]$Fresh,
    [switch]$Check
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$exe = Join-Path $root 'target\release\ternlet.exe'
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw 'Build the local executable first with cargo build --locked --release --bin ternlet.'
}
$node = (Get-Command node.exe -CommandType Application | Select-Object -First 1).Source
$fixtures = Join-Path $root 'tests\canvas'
$name = if ($Fresh) { "preview-$([Guid]::NewGuid().ToString('N'))" } else { 'preview-local' }
$out = Join-Path $fixtures "output\$name"
$profile = Join-Path $out 'Ternlet\Profiles\Default'
New-Item -ItemType Directory -Force -Path $profile | Out-Null
$settings = Join-Path $profile 'settings.json'
$session = Join-Path $profile 'session.json'
$marker = Join-Path $out 'configured.port'
try {
    $lock = [IO.File]::Open((Join-Path $out 'preview.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
} catch {
    throw 'Cannot lock this preview. Close the other launcher or use -Fresh for a new profile.'
}
$fixture = $null
$app = $null
try {
    $first = !(Test-Path -LiteralPath $marker)
    if ($first -and ((Test-Path -LiteralPath $settings) -or (Test-Path -LiteralPath $session))) {
        throw 'Unrecognized preview profile. Use -Fresh to leave it untouched.'
    }
    $port = if ($first) { 0 } else { [int](Get-Content -LiteralPath $marker -Raw) }
    $ready = "ready-$([Guid]::NewGuid().ToString('N')).port"
    $file = Join-Path $out $ready
    $fixture = Start-Process -FilePath $node -WindowStyle Hidden -WorkingDirectory $fixtures -PassThru -ArgumentList @(
        'fixture.mjs', ('"' + $out + '"'), "$port", $ready
    )
    $deadline = (Get-Date).AddSeconds(10)
    while (!(Test-Path -LiteralPath $file) -or !(Get-Item -LiteralPath $file).Length) {
        if ($fixture.HasExited -or (Get-Date) -gt $deadline) {
            throw 'Cannot start the local bookshop on the saved port. Close the old preview or try -Fresh.'
        }
        Start-Sleep -Milliseconds 100
    }
    $port = [int](Get-Content -LiteralPath $file -Raw)
    $local = "http://127.0.0.1:$port"
    $canvas = 'https://canvas.ternlet.invalid/'
    if ($first) {
        $config = @{
            edgeImportDismissed=$true; restoreSession=$true; darkMode=$false
            autoUpdate=@{autoCheck=$false}
            agentAttentionSound=$false; agentAttentionTaskbar=$false
            # Only the bundled editor and this local bookshop. Individual
            # Canvas grants and website confirmations still start empty.
            approvedOrigins=@($canvas.TrimEnd('/'),$local)
            autoApproveReadonly=$false
            selectedAgent='directApi'
            directApi=@{baseUrl="$local/v1";model='fixture';apiKey=''}
            bookmarks=@(
                @{id='catalog';title='Harbor Books';url="$local/books";folder='Studio';onBar=$true},
                @{id='visit';title='Visit the shop';url="$local/visit";folder='Studio';onBar=$true},
                @{id='fiction';title='Fiction shelf';url="$local/books#fiction";folder='Reading';onBar=$true}
            )
        }
        $tabs = @{
            tabs=@(
                @{url=$canvas;title='Ternlet Canvas'},
                @{url="$local/books";title='Harbor Books'},
                @{url="$local/visit";title='Visit Harbor Books'}
            )
            activeIndex=0
        }
        [IO.File]::WriteAllText($settings, ($config | ConvertTo-Json -Depth 6))
        [IO.File]::WriteAllText($session, ($tabs | ConvertTo-Json -Depth 4))
        [IO.File]::WriteAllText($marker, "$port")
    }
    Write-Output "Canvas playground profile at $out"
    Write-Output "Local website at $local/books. Direct API uses a scripted demo provider on the same loopback server."
    Write-Output 'Choose Build a personal start page in the Agent panel or open an example on Canvas home.'
    $old = @{}
    foreach ($key in @('LOCALAPPDATA','APPDATA','WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS','WEBVIEW2_USER_DATA_FOLDER')) {
        $old[$key] = [Environment]::GetEnvironmentVariable($key)
    }
    try {
        $env:LOCALAPPDATA = $out
        $env:APPDATA = $out
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null
        $env:WEBVIEW2_USER_DATA_FOLDER = $null
        $app = Start-Process -FilePath $exe -WorkingDirectory $out -WindowStyle Normal -PassThru
    } finally {
        foreach ($item in $old.GetEnumerator()) { [Environment]::SetEnvironmentVariable($item.Key, $item.Value) }
    }
    if ($Check) {
        $deadline = (Get-Date).AddSeconds(30)
        do {
            Start-Sleep -Milliseconds 250
            $app.Refresh()
            if ($app.HasExited -or (Get-Date) -gt $deadline) { throw 'Preview window failed to start.' }
        } until ($app.MainWindowHandle -ne 0)
        if ($app.WaitForExit(4500) -or $fixture.HasExited) { throw 'Preview exited early.' }
        if ((Invoke-WebRequest -UseBasicParsing -Uri "$local/books").Content -notmatch 'Harbor Books') {
            throw 'Local website unavailable.'
        }
        Write-Output 'Preview window and bookshop started.'
    } else {
        $app.WaitForExit()
    }
} finally {
    if ($Check -and $app -and !$app.HasExited) {
        $null = $app.CloseMainWindow()
        if (!$app.WaitForExit(8000)) { $app.Kill() }
    }
    if ($fixture -and !$fixture.HasExited) { $fixture.Kill() }
    $lock.Dispose()
}
