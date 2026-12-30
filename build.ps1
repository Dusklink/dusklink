[CmdletBinding()]
param(
    [string] $ServerAddress = $env:DUSKLINK_SERVER_ADDR,
    [switch] $Release,
    [switch] $Installer,
    [string] $InstallerName = "Dusklink",
    [switch] $WithoutFFmpeg,
    [switch] $WebOnly,
    [string] $OutputDirectory = "dist",
    [switch] $InstallerOnly,
    [switch] $IncludeWebZip
)
$ErrorActionPreference = "Stop"

function New-PortableArchive([string] $Directory, [string] $Suffix, [string[]] $Files) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = Join-Path $Directory "Dusklink-Windows-x64$Suffix.zip"
    $temp = "$archive.$PID.tmp"
    $zip = [System.IO.Compression.ZipFile]::Open($temp, 'Create')
    try {
        foreach ($file in $Files) {
            [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $zip, (Join-Path $Directory $file), $file, 'Fastest')
        }
    } finally {
        $zip.Dispose()
    }
    Move-Item -LiteralPath $temp -Destination $archive -Force
    Write-Host "Built $archive"
}

$previous = $env:DUSKLINK_SERVER_ADDR
Push-Location $PSScriptRoot
try {
    $env:DUSKLINK_SERVER_ADDR = ([string]$ServerAddress).Trim()
    $cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
    if (!$cargo) { $cargo = "$HOME\.cargo\bin\cargo.exe" }
    $buildArgs = @("build","--workspace","--locked")
    if ($IncludeWebZip -and ($WebOnly -or $InstallerOnly)) {
        throw "-IncludeWebZip requires a desktop portable build."
    }
    if ($InstallerOnly) {
        if ($WebOnly) { throw "-InstallerOnly requires a desktop client build." }
        $buildArgs = @("build","-p","dusklink","--bin","dusklink","--locked")
    } elseif ($WebOnly) {
        if ($Installer) { throw "-Installer requires a desktop client build." }
        $buildArgs = @("build","-p","dusklink-server","--locked")
    }
    $profile = "debug"
    if ($Release) {
        $buildArgs += "--release"
        $profile = "release"
    }
    & $cargo @buildArgs
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed." }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
    New-Item -ItemType Directory -Path $OutputDirectory -Force | Out-Null
    $programs = @("dusklink-server.exe")
    if (!$WebOnly) {
        Copy-Item -LiteralPath "$target/$profile/dusklink.exe" -Destination "$OutputDirectory/dusklink.exe" -Force
        $programs += "dusklink.exe"
    }
    if (!$InstallerOnly) {
        Copy-Item -LiteralPath "$target/$profile/dusklink-server.exe" -Destination "$OutputDirectory/dusklink-server.exe" -Force
    }
    # Only ship the named files. An existing server may keep its database here.
    $assets = @(
        "Start-Web.cmd", "docs/images/web-chat.png", "docs/images/web-mobile.png", "docs/images/web-roles.png", "docs/images/web-login.png",
        "README.md", "assets/dusklink.svg", "docs/guide.md", "CONTRIBUTING.md",
        "LICENSE", "LICENSE-LUCIDE", "native-audio/LICENSE-AUDIO",
        "server/docs/backend.md", "native-rtc/README.md", "native-screen/README.md",
        "native-audio/README.md", "extensions/README.md",
        "extensions/examples/team.json", "extensions/examples/dusklink_bot.py"
    )
    $webAssets = @("Start-Web.cmd","LICENSE","server/docs/backend.md","docs/images/web-login.png")
    if ($WebOnly) {
        $assets = $webAssets
    } elseif ($InstallerOnly) {
        $assets = @("LICENSE","LICENSE-LUCIDE","native-audio/LICENSE-AUDIO")
    }
    $destination = (Resolve-Path -LiteralPath $OutputDirectory).ProviderPath
    foreach ($file in $assets) {
        $path = Join-Path $destination $file
        [void][System.IO.Directory]::CreateDirectory([System.IO.Path]::GetDirectoryName($path))
        Copy-Item -LiteralPath $file -Destination $path -Force
    }
    # All desktop variants install the screen component on demand. Keep the
    # legacy -WithoutFFmpeg switch for callers expecting the -Lite filenames.
    if (!$WebOnly -and !$InstallerOnly) {
        $suffix = if ($WithoutFFmpeg) { "-Lite" } else { "" }
        New-PortableArchive $destination $suffix ($programs + $assets)
    }
    if ($WebOnly -or $IncludeWebZip) {
        New-PortableArchive $destination "-Web" (@("dusklink-server.exe") + $webAssets)
    }
    if ($Installer -or $InstallerOnly) {
        $compiler = (Get-Command makensis.exe -ErrorAction Stop).Source
        $version = ((Get-Content Cargo.toml | Select-String '^version = "([0-9.]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value)
        $defines = @("/DSOURCE=$destination", "/DVERSION=$version", "/DPRODUCT_NAME=$InstallerName")
        if ($WithoutFFmpeg) { $defines += "/DLITE" }
        & $compiler /V2 /INPUTCHARSET UTF8 @defines "$PSScriptRoot/installer/windows.nsi"
        if ($LASTEXITCODE -ne 0) { throw "NSIS packaging failed." }
    }
} finally {
    $env:DUSKLINK_SERVER_ADDR = $previous
    Pop-Location
}
