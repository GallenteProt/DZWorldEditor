$ErrorActionPreference = 'Stop'
$dest = Join-Path $env:LOCALAPPDATA 'Programs\DayZWorldCraft'
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item (Join-Path $PSScriptRoot 'DayZWorldCraft.exe') $dest -Force
Copy-Item (Join-Path $PSScriptRoot 'LICENSE') $dest -Force
Copy-Item (Join-Path $PSScriptRoot 'assets') $dest -Recurse -Force
Copy-Item (Join-Path $PSScriptRoot 'third-party') $dest -Recurse -Force
$programs = [Environment]::GetFolderPath('Programs')
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $programs 'DayZ World Craft.lnk'))
$shortcut.TargetPath = Join-Path $dest 'DayZWorldCraft.exe'
$shortcut.WorkingDirectory = $dest
$shortcut.Save()
Write-Host "Installed: $dest"
