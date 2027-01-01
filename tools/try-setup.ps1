# Installs, updates and removes on a real Windows, and looks at what is there and what is left: tools/try-setup.ps1 SETUP.exe
# Wipes the settings of rustcut of this user, so only for machines at GitHub.
param($setup)
$ErrorActionPreference = "Stop"
if (-not $env:GITHUB_ACTIONS) { throw "only at GitHub" }
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\rustcut"
$home_ = "$env:LOCALAPPDATA\Programs\rustcut"
function Must($what, $ok) { if (-not $ok) { throw "not so: $what" } else { "ok: $what" } }
function Run($file) { (Start-Process $file /S -Wait -PassThru).ExitCode }
# the uninstaller goes on as a copy of itself, and Windows keeps a file for a moment
function Soon($what, $is) { foreach ($i in 1..40) { if (& $is) { break }; Start-Sleep -Milliseconds 250 }; Must $what (& $is) }

Must "installs" ((Run $setup) -eq 0)
Must "program" (Test-Path "$home_\rustcut.exe")
Must "a name with a sign of its own" ((Get-ChildItem "$home_\speech").Count -eq 1)
Must "version" ((Get-ItemProperty $key).DisplayVersion -eq "9.9.9-beta.1")
Must "start menu" (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\rustcut.lnk")

# while it runs nothing is replaced and nothing removed. A file that somebody holds open is the same to Windows
$held = [IO.File]::Open("$home_\rustcut.exe", "Open", "Read", "Read")
Must "refuses while it runs" ((Run $setup) -ne 0)
Start-Process "$home_\uninstall.exe" /S -Wait; Start-Sleep 3
Must "stays while it runs" ((Test-Path "$home_\rustcut.exe") -and (Test-Path $key))
$held.Close()

Set-Content "$home_\files.txt" ((Get-Content "$home_\files.txt" -Encoding Unicode) + "came later.dll") -Encoding Unicode
Set-Content "$home_\came later.dll" x
Set-Content "$home_\mine.txt" x
New-Item -Force -ItemType Directory "$env:APPDATA\rustcut", "$env:LOCALAPPDATA\rustcut\models" | Out-Null
Set-Content "$env:APPDATA\rustcut\settings.json" x
foreach ($c in "rustcut.project", "Applications\rustcut.exe") {
    New-Item -Force "HKCU:\Software\Classes\$c\shell\open\command" -Value "`"$home_\rustcut.exe`" `"%1`"" | Out-Null
}
New-Item -Force "HKCU:\Software\Classes\.rustcut" -Value rustcut.project | Out-Null
Must "installs over itself" ((Run $setup) -eq 0)
Must "what came with an update is gone" (-not (Test-Path "$home_\came later.dll"))

Start-Process "$home_\uninstall.exe" /S -Wait
Soon "program gone" { -not (Test-Path "$home_\uninstall.exe") }
Must "only what is not ours is left" ((Get-ChildItem -Force $home_).Name -eq "mine.txt")
Must "settings stay" (Test-Path "$env:APPDATA\rustcut\settings.json")
Must "models gone" (-not (Test-Path "$env:LOCALAPPDATA\rustcut"))
Must "off the list" (-not (Test-Path $key))
Must "start menu gone" (-not (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\rustcut.lnk"))
foreach ($c in "rustcut.project", "Applications\rustcut.exe", ".rustcut") { Must "$c forgotten" (-not (Test-Path "HKCU:\Software\Classes\$c")) }

New-Item -Force "HKCU:\Software\Classes\rustcut.project\shell\open\command" -Value '"C:\other\rustcut.exe" "%1"' | Out-Null
Must "installs again" ((Run $setup) -eq 0)
Start-Process "$home_\uninstall.exe" /S -Wait
Soon "gone again" { -not (Test-Path $key) }
Must "another copy stays known" (Test-Path "HKCU:\Software\Classes\rustcut.project")
Remove-Item -Recurse "HKCU:\Software\Classes\rustcut.project"
exit 0
