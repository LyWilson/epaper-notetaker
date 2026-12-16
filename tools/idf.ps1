# Usage: powershell -File tools\idf.ps1 <project dir> <idf.py args...>
# (no param() block: PowerShell would treat "-p" as an abbreviation of a named parameter)
$Project = $args[0]
$IdfArgs = @($args | Select-Object -Skip 1)
. C:\Espressif\tools\Microsoft.v5.5.1.PowerShell_profile.ps1 *> $null
Set-Location $Project
idf.py @IdfArgs
exit $LASTEXITCODE
