# start_vivw.ps1 - start the VIVW daemon (in its own window) and the GUI
Stop-Process -Name vivw-daemon -ErrorAction SilentlyContinue

# 1) Daemon in a separate PowerShell window
Start-Process powershell -ArgumentList '-NoExit', '-Command', "cd '$PSScriptRoot\daemon'; cargo run"

# 2) Give the daemon a few seconds to start
Start-Sleep -Seconds 5

# 3) GUI, using the virtual environment's Python directly (no activation needed)
Set-Location "$PSScriptRoot\gui"
& "$PSScriptRoot\.venv\Scripts\python.exe" -m vivw_gui.main
Set-Location $PSScriptRoot