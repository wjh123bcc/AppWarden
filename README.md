# AppWarden

基于 Rust + Tauri v2 的 Windows 11 轻量化应用管理与强制静默卸载工具。

前端使用 Vue 3、TypeScript 和 TailwindCSS。

## 开发

```powershell
cd D:\AppWarden
pnpm install
pnpm run tauri dev
```

## 打包

云端使用 GitHub Actions 构建 NSIS 安装包；推送 `v*` 标签即可触发发布。
