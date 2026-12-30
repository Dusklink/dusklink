# Build both desktop installers and portable ZIPs. Screen tools are installed in-app.
[CmdletBinding()]
param([string] $OutputDirectory = "dist-release")
$ErrorActionPreference = "Stop"
$previousSetup = $env:DUSKLINK_FIXED_SETUP
Push-Location $PSScriptRoot
try {
    if (Test-Path -LiteralPath $OutputDirectory) {
        throw "Use a new output directory to keep release assets separate."
    }
    $out = (New-Item -ItemType Directory -Path $OutputDirectory).FullName
    $stage = Join-Path $out "build"
    # The fixed client must only install updates from its own release asset.
    $env:DUSKLINK_FIXED_SETUP = "Dusklink-Setup-x64-Public-Server.exe"
    & .\build.ps1 -ServerAddress "tls://dusklink.lnatpunblhna.org:47830" -InstallerName "Dusklink Public Server" -Release -InstallerOnly -OutputDirectory $stage
    Move-Item -LiteralPath "$stage/Dusklink-Setup-x64.exe" -Destination "$out/$env:DUSKLINK_FIXED_SETUP"

    $env:DUSKLINK_FIXED_SETUP = $null
    & .\build.ps1 -ServerAddress "" -Release -Installer -IncludeWebZip -OutputDirectory $stage
    # Installed versions discover updates by this exact filename.
    Move-Item -LiteralPath "$stage/Dusklink-Setup-x64.exe", "$stage/Dusklink-Windows-x64.zip", "$stage/Dusklink-Windows-x64-Web.zip" -Destination $out
    $assets = Get-ChildItem -LiteralPath $out -File | Sort-Object Name
    $assets | ForEach-Object {
        $hash = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $($_.Name)"
    } | Set-Content -LiteralPath "$out/SHA256SUMS.txt" -Encoding ascii
} finally {
    $env:DUSKLINK_FIXED_SETUP = $previousSetup
    Pop-Location
}
