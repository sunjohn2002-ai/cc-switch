param(
    [string]$InvokeName = "",
    [string]$SetName = "",
    [string]$SetValue = "",
    [string]$Dump = "",
    [string]$Log = "C:/Users/teadr/AppData/Local/Temp/ccswitch-devhome/uia.log"
)

# Drive the `tauri dev` window through UI Automation.
#
# A Radix Switch exposes TogglePattern (not InvokePattern), so patterns are tried
# in order: Toggle -> Invoke -> SelectionItem. Console output gets CJK mangled by
# the codepage, so every result line also goes to $Log as UTF-8.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase

function Note([string]$m) {
  Add-Content -Path $Log -Value $m -Encoding UTF8
  Write-Output ($m -replace "[^\x20-\x7E]", "?")
}

$procs = Get-Process cc-switch -ErrorAction SilentlyContinue |
  Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -notlike "*-siw" } |
  Sort-Object StartTime -Descending
if (-not $procs) { Note "FATAL no app window"; exit 3 }

$root = [System.Windows.Automation.AutomationElement]::RootElement
$cond = New-Object System.Windows.Automation.PropertyCondition(
    [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $procs[0].Id)
$win = $root.FindFirst([System.Windows.Automation.TreeScope]::Children, $cond)
if (-not $win) { Note "FATAL no UIA element"; exit 4 }

$all = $win.FindAll(
    [System.Windows.Automation.TreeScope]::Descendants,
    [System.Windows.Automation.Condition]::TrueCondition)

$wanted = @("Button", "Edit", "CheckBox", "ComboBox", "TabItem", "ListItem", "Text", "Group")
$lines = @()
$didInvoke = -not [bool]$InvokeName
$didSet = -not [bool]$SetName

foreach ($e in $all) {
  $ct = ""; $name = ""
  try { $ct = $e.Current.ControlType.ProgrammaticName -replace "ControlType.", ""; $name = $e.Current.Name }
  catch { continue }
  if ($wanted -contains $ct) { $lines += "$ct`t$name" }

  if (-not $didInvoke -and $name -match $InvokeName -and $wanted -contains $ct) {
    $done = $false
    foreach ($patId in @(
        [System.Windows.Automation.TogglePattern]::Pattern,
        [System.Windows.Automation.InvokePattern]::Pattern,
        [System.Windows.Automation.SelectionItemPattern]::Pattern)) {
      try {
        $pat = $e.GetCurrentPattern($patId)
        if ($pat) {
          if ($patId.Id -eq [System.Windows.Automation.TogglePattern]::Pattern.Id) {
            ([System.Windows.Automation.TogglePattern]$pat).Toggle()
          } elseif ($patId.Id -eq [System.Windows.Automation.InvokePattern]::Pattern.Id) {
            ([System.Windows.Automation.InvokePattern]$pat).Invoke()
          } else {
            ([System.Windows.Automation.SelectionItemPattern]$pat).Select()
          }
          Note "INVOKED($patId) $ct '$name'"
          $done = $true; break
        }
      } catch { }
    }
    if ($done) { $didInvoke = $true } else { Note "NO PATTERN for $ct '$name'" }
  }

  if (-not $didSet -and $ct -in @("Edit", "ComboBox") -and $name -match $SetName) {
    try {
      $e.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($SetValue)
      Note "SET $ct '$name' = '$SetValue'"
      $didSet = $true
    } catch { Note "SET FAILED $ct '$name': $($_.Exception.Message)" }
  }
}

if (-not $didInvoke -and $InvokeName) { Note "NOT FOUND to invoke: $InvokeName" }
if (-not $didSet -and $SetName) { Note "NOT FOUND to set: $SetName" }
if ($Dump) { $lines | Set-Content -Encoding UTF8 $Dump; Note "dumped $($lines.Count) elements -> $Dump" }
