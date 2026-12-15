param([Parameter(Mandatory = $true)][string]$Find)

# Print the on-screen bounding rectangle of elements whose Name matches $Find,
# to tell "not rendered" apart from "rendered somewhere we cannot see".
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase

$procs = Get-Process cc-switch -ErrorAction SilentlyContinue |
  Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -notlike "*-siw" } |
  Sort-Object StartTime -Descending
$root = [System.Windows.Automation.AutomationElement]::RootElement
$cond = New-Object System.Windows.Automation.PropertyCondition(
    [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $procs[0].Id)
$win = $root.FindFirst([System.Windows.Automation.TreeScope]::Children, $cond)
$wb = $win.Current.BoundingRectangle
Write-Output "window rect: x=$($wb.X) y=$($wb.Y) w=$($wb.Width) h=$($wb.Height)"

$all = $win.FindAll(
    [System.Windows.Automation.TreeScope]::Descendants,
    [System.Windows.Automation.Condition]::TrueCondition)
foreach ($e in $all) {
  try {
    if ($e.Current.Name -match $Find) {
      $r = $e.Current.BoundingRectangle
      $off = ($r.X -lt $wb.X -or $r.Right -gt $wb.Right -or $r.Y -lt $wb.Y -or $r.Bottom -gt $wb.Bottom)
      Write-Output ("{0}`t'{1}'`tx={2} y={3} w={4} h={5}`t{6}" -f `
          ($e.Current.ControlType.ProgrammaticName -replace "ControlType.", ""),
          $e.Current.Name, [int]$r.X, [int]$r.Y, [int]$r.Width, [int]$r.Height,
          $(if ($off) { "OFF-SCREEN" } else { "visible" }))
    }
  } catch {}
}
