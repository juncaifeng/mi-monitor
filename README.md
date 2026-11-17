# mi-monitor

Windows 桌面悬浮窗监控组件（Rust + Tauri 2 + Svelte 5）。

轮询阿里云三类监控数据源，在屏幕边缘的迷你悬浮条上展示活跃告警数，
点击展开详情面板；支持本地阈值规则触发 Windows 系统通知。

## 窗口形态

- **悬浮条**（`main`，320×44）：常驻屏幕边缘，显示 P1/P2/P3+/SLS 计数，可拖动、位置记忆
- **面板**（`panel`，320×540）：独立固定尺寸窗口，点击悬浮条展开时显示并定位到悬浮条下方
  （空间不足时自动放到上方），收起即隐藏

两个窗口均为固定尺寸，**不做运行时 resize** —— 规避 Windows 上透明 WebView2 窗口
resize 后不重绘的已知问题。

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

## MQ 积压（ARMS Prometheus）

除了告警类数据源，还通过 ARMS Prometheus HTTP API 查询 MQ 积压：

- 鉴权：同一套 AK/SK → `GetPrometheusApiToken` 换取 Token（Bearer），Token 缓存 30 分钟
- 查询地址：`http://{region}.arms.aliyuncs.com:9090/api/v1/prometheus/{实例ID}/{uid}/{product}/{region}/api/v1/query`
  （该接口只支持 HTTP，9090 端口不支持 TLS）
- 默认配置：region=`cn-shanghai`、实例 ID=`9947fc4dfc4fb4bdc34ef721b59fca2f`、
  uid=`1692851808312668`、product=`cloud-product-amqp`
- 总量 PromQL：`sum(rabbitmq_queue_messages_ready)`（`rabbitmq_queue_accumulation` 在该实例中不存在）
- Top 队列：`topk(10, sum by (queueName, vHost) (rabbitmq_queue_messages_ready) > 0)`
- 展示：悬浮条 `MQ` 胶囊 + 面板 MQ 卡片与 Top 队列列表
- 阈值指标：`mq_backlog`（默认规则：积压 ≥ 100 触发通知，冷却 30 分钟）

## 告警统计口径

KPI 中的 P1/P2/P3+ 均为**去重后的当前活跃告警数**（按告警规则/名称去重，不是事件条数）：

| 数据源 | 活跃判定 | 去重键 |
|---|---|---|
| ARMS | `Status == Active` 的事件 | 告警名称 + 等级（同一告警多次评估产生的重复行只算 1 个） |
| CMS | 按（规则 + 实例 + 监控项）取窗口内**最新一条**事件，非 OK 即活跃 | 规则 + 实例 + 监控项 |
| SLS | 最近 15 分钟内 `alert.status = firing` 且 `fire_time > 0` | 告警名称 + region（服务端 SQL 聚合） |

- `P3+` = P3 与 P4 之和；`active_total` = P1 + P2 + P3+
- 告警列表同样按（来源 + 名称 + 等级）去重，只保留最新一条，展示每条规则当前状态
- 「24h 条数」：ARMS 为窗口内事件行数（≤100），CMS 为 `DescribeAlertLogCount` 的 P2+P3+P4 事件总数，
  SLS 为应用运行期间滚动 24h 内出现过的触发告警名称数
- SLS「规则报错」= 最近 15 分钟内 `alert.status = error` 的告警规则数

## AI 对话分析（Agent 服务）

桌面/手机面板点击告警 → 深度分析 → 进入对话页（或独立对话窗口），Agent 自动调用
`tools/mi-alert` 追踪规则、历史、关联告警、指标、链路和日志，流式输出思考过程和分析报告。

Agent 是独立进程，需先启动：

```bash
# Windows：双击 agent-service/start.bat
# 或
cd agent-service && python -m uvicorn app.main:app --host 0.0.0.0 --port 8787
```

- 供应商 schema：`agent-service/providers.yaml`（OpenCode Go / DeepSeek / 通义 / OpenAI /
  Kimi / GLM / 豆包 / OpenRouter / Ollama / Anthropic / 自定义）
- 服务端配置：`agent-service/config.json`（provider/model/api_key，已 gitignore）
- 手机端：设置里填 Agent 服务地址（局域网/公网）+ Token

## Android（APK + 桌面小组件）

Android 端与桌面端共用 Tauri 工程和前端，小组件用原生 Kotlin 实现：

- **桌面小组件**：`MqWidgetProvider` + `RemoteViews`，显示 P1 / P2 / P3+ / MQ 积压
- **前台服务**：`MonitorService` 每 60 秒轮询 ARMS / CMS / Prometheus，更新小组件和常驻通知
- **锁屏可见**：常驻通知在锁屏上显示；小米 HyperOS 的锁屏小组件没有公开第三方 API，因此不做
- **配置来源**：读取 Tauri 写入的 `settings.json`（AK/SK、region、MQ Prometheus 配置、阈值）
- **权限**：Android 13+ 首次启动会申请通知权限；小米需在系统设置中允许自启动/后台运行，避免服务被杀

原生代码放在 `android/overlay/`，由 `scripts/android_overlay.py` 在 CI 中注入 Tauri 生成的
`src-tauri/gen/android` 工程（生成目录不入库）。

CI：`.github/workflows/android.yml`

- push `dev`（相关路径变更）→ 构建 debug APK（arm64）→ 上传 artifact
- push tag `android-v*` → 构建 APK 并创建 GitHub Release

本地如需构建（需要 JDK 17 + Android SDK/NDK）：

```bash
npx tauri android init --ci
python scripts/android_overlay.py
npx tauri android build --debug --apk --target aarch64 --config src-tauri/tauri.android.conf.json
```

## 配置迁移（加密导入/导出）

桌面端可把全部配置（AK/SK、region、Prometheus/MQ、阈值规则）导出为加密文件，
传到手机后在 App 设置里导入，避免在手机上重复录入。

- **算法**：Argon2id 派生密钥（64 MiB 内存、3 轮、1 并行）→ XChaCha20-Poly1305 AEAD
- **文件格式**：`MIMONCFG` magic + 版本 + KDF 参数 + 16 字节随机 salt + 24 字节随机 nonce + 密文
- **完整性**：整个头部（算法参数/salt/nonce）作为 AEAD 附加数据认证，篡改会解密失败
- **口令要求**：至少 12 位；口令不会写入文件，需通过安全渠道单独传递
- **文件位置**：桌面端导出到系统「下载」目录 `mi-monitor-config.mienc`
- **导入**：手机 App → 设置 → 配置迁移 → 选择文件 + 输入口令；导入后 60 秒内前台服务生效
- **注意**：导出内容不含窗口位置（设备相关）；导入会覆盖手机端现有配置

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
