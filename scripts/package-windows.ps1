# Builds the installer and the zip in dist\, each with a SHA-256 file.
# Needs Inno Setup 6: winget install JRSoftware.InnoSetup
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)

$compiler = "${env:ProgramFiles(x86)}", $env:ProgramFiles, "$env:LOCALAPPDATA\Programs" |
    ForEach-Object { "$_\Inno Setup 6\ISCC.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $compiler) { throw 'Inno Setup 6 is missing. Run: winget install JRSoftware.InnoSetup' }

cargo build --release --locked -p eyeprotect
if ($LASTEXITCODE) { throw 'The build failed.' }

New-Item -ItemType Directory -Force dist | Out-Null
$files = 'target\release\eyeprotect.exe', 'README.md', 'LICENSE', 'crates\app\assets\AtkinsonHyperlegibleNext-LICENSE.txt'
Compress-Archive -Path $files -DestinationPath dist\eyeprotect-windows-x64.zip -Force
& $compiler /Qp installer\eyeprotect.iss
if ($LASTEXITCODE) { throw 'The installer could not be built.' }

foreach ($name in 'eyeprotect-setup.exe', 'eyeprotect-windows-x64.zip') {
    $hash = (Get-FileHash "dist\$name" -Algorithm SHA256).Hash.ToLower()
    # The app reads this file to check an update, so keep the format.
    "$hash  $name" | Set-Content "dist\$name.sha256" -Encoding ascii
}
Get-ChildItem dist -File | Select-Object Name, Length
