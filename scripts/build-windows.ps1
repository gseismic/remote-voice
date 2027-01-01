# 使用 Windows x64 MSVC 本机构建当前用户安装包，不携带 VB-CABLE。
param([switch]$DebugBuild)
$ErrorActionPreference = "Stop"
if ($env:OS -ne "Windows_NT") { throw "请在 Windows 环境构建" }
Push-Location (Join-Path $PSScriptRoot "../mac-app-tauri")
try {
    pnpm install --frozen-lockfile
    if ($LASTEXITCODE -ne 0) { throw "安装前端依赖失败" }
    $buildArgs = @("exec", "tauri", "build", "--ci", "--target", "x86_64-pc-windows-msvc", "--bundles", "nsis")
    if ($DebugBuild) { $buildArgs += "--debug" }
    $buildArgs += @("--", "--locked")
    pnpm @buildArgs
    if ($LASTEXITCODE -ne 0) { throw "构建 NSIS 安装包失败" }
} finally {
    Pop-Location
}
