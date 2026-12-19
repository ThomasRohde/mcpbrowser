# Run the local release build with its own profile, local practice page and
# sample favorites. Run again to check session restore, or use -Fresh.
[CmdletBinding()]
param([switch]$Fresh, [switch]$Check)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$exe = Join-Path $root 'target\release\ternlet.exe'
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw 'Build the local executable with cargo build --locked --release --bin ternlet.'
}
$node = (Get-Command node.exe -CommandType Application | Select-Object -First 1).Source
$name = if ($Fresh -or $Check) { "preview-$([Guid]::NewGuid().ToString('N'))" } else { 'preview' }
$dir = Join-Path $root "reports\chrome\$name"
$profile = Join-Path $dir 'Ternlet\Profiles\Default'
New-Item -ItemType Directory -Force -Path $profile | Out-Null
$settings = Join-Path $profile 'settings.json'
$session = Join-Path $profile 'session.json'
$marker = Join-Path $dir 'preview.port'
$server = $null
$window = $null
try {
    $lock = [IO.File]::Open((Join-Path $dir 'preview.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
} catch {
    throw 'Close your other preview first, or use -Fresh for a new one.'
}
try {
    $first = !(Test-Path -LiteralPath $marker)
    if ($first -and ((Test-Path -LiteralPath $settings) -or (Test-Path -LiteralPath $session))) {
        throw 'Unrecognized preview profile. Use -Fresh to leave it untouched.'
    }
    $port = if ($first) { 0 } else { [int](Get-Content -LiteralPath $marker -Raw) }
    $ready = Join-Path $dir 'site.url'
    $server = Start-Process -FilePath $node -WindowStyle Hidden -PassThru -WorkingDirectory (Join-Path $root 'tests\chrome') -ArgumentList @(
        'fixture.mjs', '--port', "$port"
    ) -RedirectStandardOutput $ready -RedirectStandardError (Join-Path $dir 'site.err')
    $until = (Get-Date).AddSeconds(10)
    do {
        Start-Sleep -Milliseconds 100
        if ($server.HasExited -or (Get-Date) -gt $until) {
            throw 'Cannot start the practice page on its saved port. Try -Fresh for another preview.'
        }
        $url = Get-Content -LiteralPath $ready -First 1 -ErrorAction SilentlyContinue
    } until ($url -match '^http://127\.0\.0\.1:(\d+)/$')
    $site = $url.TrimEnd('/')
    if ($first) {
        $items = @(
            @('Nordhavn', "$site/north"),
            @('Islands Brygge', "$site/south"),
            @('WebMCP Playground', 'ternlet://playground'),
            @('GitHub', 'https://github.com/'),
            @('MDN Web Docs', 'https://developer.mozilla.org/'),
            @('Wikipedia', 'https://en.wikipedia.org/'),
            @('Microsoft Learn', 'https://learn.microsoft.com/'),
            @('Rust', 'https://www.rust-lang.org/'),
            @('OpenStreetMap', 'https://www.openstreetmap.org/'),
            @('Copenhagen', 'https://www.visitcopenhagen.com/'),
            @('Helsinki', 'https://www.hel.fi/'),
            @('Tokyo Metro', 'https://www.tokyometro.jp/'),
            @('BBC News', 'https://www.bbc.com/news'),
            @('Internet Archive', 'https://archive.org/'),
            @('The history of the Copenhagen waterfront', "$site/long"),
            @('Vesterbro', "$site/west"),
            @('Built-in Canvas', 'https://canvas.ternlet.invalid/'),
            @('The Harbour library', "$site/?shelf=1")
        )
        $favorites = for ($i=0; $i -lt $items.Count; $i++) {
            $folder = if ($i -lt 2 -or $i -ge 14) { 'Travel / Copenhagen' } else { 'Reading' }
            @{ id="example-$i"; title=$items[$i][0]; url=$items[$i][1]; folder=$folder; onBar=($i -ne 17) }
        }
        $config = @{
            edgeImportDismissed=$true; darkMode=$false; restoreSession=$true
            bookmarks=$favorites; autoUpdate=@{ autoCheck=$false }
            downloadFolder=(Join-Path $dir 'downloads')
            agentAttentionSound=$false; agentAttentionTaskbar=$false
        }
        $tabs = @{
            tabs=@(
                @{url='ternlet://favorites';title='Favorites';pinned=$true},
                # Windows PowerShell 5 serializes the original Get-Content
                # value with provider metadata. Store a plain URL string.
                @{url="$site/";title='Harbour walks'},
                @{url="$site/north";title='Nordhavn'},
                @{url="$site/south";title='Islands Brygge'},
                @{url='ternlet://playground';title='WebMCP Playground'},
                @{url='https://canvas.ternlet.invalid/';title='Canvas'}
            )
            activeIndex=1
        }
        [IO.File]::WriteAllText($settings, ($config | ConvertTo-Json -Depth 6))
        [IO.File]::WriteAllText($session, ($tabs | ConvertTo-Json -Depth 4))
        [IO.File]::WriteAllText($marker, "$(([uri]$url).Port)")
    }
    $old = @{}
    foreach ($key in @('LOCALAPPDATA','APPDATA','WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS','WEBVIEW2_USER_DATA_FOLDER')) {
        $old[$key] = [Environment]::GetEnvironmentVariable($key)
    }
    Write-Output "Using the local Ternlet build and separate preview folder $dir"
    Write-Output 'Try Ctrl+D, drag a link onto the bar or strip, or find a tab with Ctrl+Shift+A.'
    try {
        $env:LOCALAPPDATA=$dir
        $env:APPDATA=$dir
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=$null
        $env:WEBVIEW2_USER_DATA_FOLDER=$null
        $style = if ($Check) { 'Hidden' } else { 'Normal' }
        $window = Start-Process -FilePath $exe -WorkingDirectory $dir -WindowStyle $style -PassThru
    } finally {
        foreach ($item in $old.GetEnumerator()) { [Environment]::SetEnvironmentVariable($item.Key, $item.Value) }
    }
    if ($Check) {
        $until = (Get-Date).AddSeconds(25)
        do {
            Start-Sleep -Milliseconds 400
            if ($window.HasExited -or $server.HasExited -or (Get-Date) -gt $until) {
                throw 'The preview did not load the practice page.'
            }
        } until ((Get-Content -LiteralPath $session -Raw -Encoding utf8) -match 'Harbour walks . K')
        Write-Output 'Practice page loaded in the isolated local build.'
    } else {
        $window.WaitForExit()
    }
} finally {
    if ($Check -and $window -and !$window.HasExited) {
        $null = $window.CloseMainWindow()
        if (!$window.WaitForExit(3000)) { $window.Kill() }
    }
    if ($server -and !$server.HasExited) { $server.Kill() }
    $lock.Dispose()
}
