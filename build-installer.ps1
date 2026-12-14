$ErrorActionPreference = 'Stop'
$env:RUSTFLAGS = '-D warnings'

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$setupScript = Join-Path $root 'installer\kaptur.iss'
$manifest = Join-Path $root 'Cargo.toml'
$releaseExe = Join-Path $root 'target\release\kaptur.exe'
$iconPng = Join-Path $root 'ui\logo.png'
$iconIco = Join-Path $root 'ui\kaptur.ico'

Push-Location $root
try {
    if (-not (Test-Path -LiteralPath $iconPng -PathType Leaf)) {
        throw "Logo source was not found: $iconPng"
    }
    if (-not (Test-Path -LiteralPath $manifest -PathType Leaf)) {
        throw "Workspace manifest was not found: $manifest"
    }

    # Read the version specifically from [workspace.package]. A generic
    # version-line search can accidentally match a dependency version and
    # is sensitive to manifest formatting. Parse the section line by line.
    $workspaceManifest = Get-Content -LiteralPath $manifest -Raw -Encoding UTF8
    $inWorkspacePackage = $false
    $workspaceVersion = $null
    foreach ($manifestLine in ($workspaceManifest -split '\r?\n')) {
        $trimmedLine = $manifestLine.Trim().TrimStart([char]0xFEFF)
        if ($trimmedLine -match '^\[([^\]]+)\]$') {
            $inWorkspacePackage = ($Matches[1] -eq 'workspace.package')
            continue
        }
        if ($inWorkspacePackage -and $trimmedLine -match '^version\s*=\s*"([^"]+)"(?:\s*#.*)?$') {
            $workspaceVersion = $Matches[1]
            break
        }
    }
    if ([string]::IsNullOrWhiteSpace($workspaceVersion)) {
        throw "Could not read the version from the [workspace.package] section in Cargo.toml: $manifest"
    }

    $installerLines = Get-Content -LiteralPath $setupScript -Encoding UTF8
    $installerVersion = $null
    foreach ($installerLine in $installerLines) {
        if ($installerLine.Trim() -match '^#define\s+AppVersion\s+"([^"]+)"\s*$') {
            $installerVersion = $Matches[1]
            break
        }
    }
    if ($installerVersion -ne $workspaceVersion) {
        throw "Installer version does not match Cargo.toml version $workspaceVersion. Found: $installerVersion"
    }

    Write-Host 'Building native Kaptur release...'
    & cargo build --release --locked -p kaptur-app
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo build failed with exit code $LASTEXITCODE."
    }
    if (-not (Test-Path -LiteralPath $releaseExe -PathType Leaf)) {
        throw "Release executable was not created: $releaseExe"
    }
    if (-not (Test-Path -LiteralPath $iconIco -PathType Leaf)) {
        throw "Build did not generate the Windows icon from ui\logo.png: $iconIco"
    }

    $compiler = Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue
    if ($compiler) {
        $compilerPath = $compiler.Source
    } else {
        $compilerPath = Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'
        if (-not (Test-Path -LiteralPath $compilerPath -PathType Leaf)) {
            $compilerPath = Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'
        }
    }
    if (-not (Test-Path -LiteralPath $compilerPath -PathType Leaf)) {
        throw 'Inno Setup 6 compiler (ISCC.exe) was not found. Install Inno Setup 6 and retry.'
    }

    Write-Host 'Compiling native installer (no FFmpeg/FFprobe payload)...'
    & $compilerPath $setupScript
    if ($LASTEXITCODE -ne 0) {
        throw "Inno Setup compilation failed with exit code $LASTEXITCODE."
    }

    $output = Join-Path $root ("dist\Kaptur-Setup-{0}.exe" -f $workspaceVersion)
    if (-not (Test-Path -LiteralPath $output -PathType Leaf)) {
        throw "Installer output was not created: $output"
    }
    $sizeMb = [math]::Round((Get-Item -LiteralPath $output).Length / 1MB, 1)
    Write-Host "Installer created: $output ($sizeMb MB)"
} finally {
    Pop-Location
}
