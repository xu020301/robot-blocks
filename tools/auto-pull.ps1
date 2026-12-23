# RobotBlocks 自动同步：每 30 秒 git pull 一次（需代理开着）
# 用法：在仓库根目录右键“使用 PowerShell 运行”，或终端执行 .\tools\auto-pull.ps1
# 停止：Ctrl+C
Set-Location (Split-Path $PSScriptRoot -Parent)
Write-Host "自动同步已启动，每 30 秒拉取一次，Ctrl+C 停止" -ForegroundColor Cyan
while ($true) {
    $out = git pull --ff-only 2>&1
    if ($out -notmatch "Already up to date") {
        Write-Host ("[{0}] {1}" -f (Get-Date -Format "HH:mm:ss"), ($out -join " ")) -ForegroundColor Green
    }
    Start-Sleep -Seconds 30
}
