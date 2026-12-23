# Builds dist\eyeprotect-windows-x64.zip and its SHA-256 file.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)

cargo build --release --locked -p eyeprotect
if ($LASTEXITCODE) { throw 'The build failed.' }

New-Item -ItemType Directory -Force dist | Out-Null
$zip = 'dist\eyeprotect-windows-x64.zip'
$files = 'target\release\eyeprotect.exe', 'README.md', 'LICENSE', 'crates\app\assets\AtkinsonHyperlegibleNext-LICENSE.txt'
Compress-Archive -Path $files -DestinationPath $zip -Force

$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
"$hash  eyeprotect-windows-x64.zip" | Set-Content "$zip.sha256" -Encoding ascii
Get-ChildItem dist | Select-Object Name, Length
