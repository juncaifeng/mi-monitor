# mi-monitor

Windows 桌面悬浮窗监控组件（Rust + Tauri 2 + Svelte 5）。

轮询阿里云三类监控数据源，在屏幕边缘的迷你悬浮条上展示活跃告警数，
点击展开详情面板；支持本地阈值规则触发 Windows 系统通知。

## 数据源

| 数据源 | API | 说明 |
|---|---|---|
| ARMS | `ListAlertEvents` | 应用监控告警事件（Active / Resolved） |
| CMS 云监控 | `DescribeAlertLogList` / `DescribeAlertLogCount` | 云产品报警历史，按最新事件推导活跃状态 |
| SLS 告警中心 | `GetLogs`（internal-alert-center-log） | 服务端 SQL 聚合触发中告警与规则执行报错 |

告警等级统一为 P1–P4：

- ARMS：critical→P1、error→P2、warning→P3、page→P4
- CMS：P2/P3/P4 对应同级
- SLS：severity 2–3→P1、4–5→P2、6–7→P3、8–9→P4

## 构建与发布（全程在 CI，不在本地构建）

- `dev` 分支每次 push → **dev-ci** 自动构建 debug 安装包并上传 artifact（14 天保留）
- 打 tag（`0.*`，例如 `0.1.0`）→ **release** 构建正式安装包并创建 GitHub Release
- PR 到 `dev` / `main` 也会跑 dev-ci 校验

发版步骤：

```bash
# 修改版本号：package.json / src-tauri/Cargo.toml / src-tauri/tauri.conf.json
git tag 0.1.0
git push origin 0.1.0
```

## 安装与配置

1. 从 GitHub Release 下载 NSIS 安装包（或从 dev-ci artifact 下载体验版）
2. 首次启动后右键托盘图标 →「设置」
3. 填写 AccessKey ID / Secret 与 Region（默认 `cn-hangzhou`），保存
4. 点「测试连接」确认三个数据源连通；点「测试通知」验证系统通知

凭证只保存在本机 `%APPDATA%/com.juncaifeng.mi-monitor/settings.json`，不会进入仓库。
建议为应用单独创建 **只读 RAM 子账号**，授予：

- `arms:ListAlertEvents`
- `cms:DescribeAlertLogList`
- `cms:DescribeAlertLogCount`
- `log:GetLogStoreLogs`（SLS 告警中心 project）

## 阈值规则

默认规则：

- P1 活跃告警 ≥ 1 → 通知（冷却 30 分钟）
- 30 分钟内新增 P2+ 告警 ≥ 5 → 通知（冷却 30 分钟）
- SLS 触发中告警 ≥ 1 → 通知（冷却 30 分钟）
- SLS 规则执行报错 ≥ 1 → 通知（冷却 60 分钟）

可在设置页增删规则、调整阈值与冷却时间。通知通过
`tauri-plugin-notification` 走 Windows Toast（NSIS 安装后带开始菜单快捷方式，通知身份正常）。

## 开发

```bash
npm install
npm run tauri dev   # 本地调试（可选；正式构建走 CI）
```

> SLS 轮询按查询扫描量计费，默认 60 秒间隔、15 分钟窗口的聚合查询成本很低，
> 可将轮询间隔调大以进一步降低费用。
