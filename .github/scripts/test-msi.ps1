# Installs Foyer.msi silently on a throwaway CI machine and checks what it left behind.
#   test-msi.ps1 -Msi Foyer.msi -Exe Foyer.exe
param([Parameter(Mandatory)] [string] $Msi, [Parameter(Mandatory)] [string] $Exe)
$ErrorActionPreference = 'Stop'

$msiPath = (Resolve-Path $Msi).Path
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Foyer'
$program = Join-Path $folder 'Foyer.exe'
$settings = Join-Path $env:APPDATA 'Foyer\config.json'
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Foyer.lnk'
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Foyer.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

function Invoke-Msi([string[]] $Arguments) {
    $p = Start-Process msiexec.exe -ArgumentList ($Arguments + @('/qn', '/l*v', 'msi.log')) -Wait -PassThru
    if ($p.ExitCode -ne 0) {
        Get-Content msi.log -Tail 60
        throw "msiexec $Arguments failed with $($p.ExitCode)"
    }
}
function Get-SignIn { (Get-ItemProperty $run -Name Foyer -ErrorAction SilentlyContinue).Foyer }
function Assert($condition, [string] $what) {
    if (-not $condition) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}

Write-Host '--- a new user: default options'
Assert (-not (Test-Path $settings)) 'the machine starts without Foyer settings'
Invoke-Msi @('/i', "`"$msiPath`"")
Assert (Test-Path $program) 'Foyer.exe is installed for the user'
Assert ((Get-FileHash $program).Hash -eq (Get-FileHash $Exe).Hash) 'it is the released program'
Assert (Test-Path $startMenu) 'Start menu shortcut'
Assert (Test-Path $desktop) 'desktop shortcut by default'
Assert (-not (Get-SignIn)) 'does not start at sign-in unless asked'
Invoke-Msi @('/x', "`"$msiPath`"")
Assert (-not (Test-Path $program)) 'uninstall removes the program'
Assert (-not (Test-Path $desktop)) 'uninstall removes the desktop shortcut'

Write-Host '--- a new user who ticks start at sign-in'
Remove-Item 'HKCU:\Software\Foyer' -Recurse -Force -ErrorAction SilentlyContinue
Invoke-Msi @('/i', "`"$msiPath`"", 'STARTATSIGNIN=1')
Assert ((Get-SignIn) -eq "`"$program`" --startup") 'starts at sign-in, in the tray'
Invoke-Msi @('/x', "`"$msiPath`"")
Assert (-not (Get-SignIn)) 'uninstall removes the sign-in entry'

Write-Host '--- someone already using Foyer.exe: their choices are kept'
Remove-Item 'HKCU:\Software\Foyer' -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Split-Path $settings) | Out-Null
Set-Content $settings '{"token":"keep-me"}' -Encoding utf8
# A clean machine has no Run key once the uninstall above has removed its only value.
if (-not (Test-Path $run)) { New-Item $run -Force | Out-Null }
New-ItemProperty $run -Name Foyer -Value '"C:\portable\Foyer.exe" --startup' -PropertyType String -Force | Out-Null
Invoke-Msi @('/i', "`"$msiPath`"")
Assert ((Get-SignIn) -eq "`"$program`" --startup") 'start at sign-in stays on, now pointing at the installed program'
Assert (-not (Test-Path $desktop)) 'no new desktop shortcut'
Assert ((Get-Content $settings -Raw) -match 'keep-me') 'settings are untouched'
Invoke-Msi @('/x', "`"$msiPath`"")
Assert (Test-Path $settings) 'uninstall leaves settings'
Remove-Item (Split-Path $settings) -Recurse -Force
Write-Host 'Installer checks passed.'
