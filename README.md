# WorkTool

个人使用的 Windows / macOS 桌面工具箱，基于 **Tauri 2 + Vue 3 + TypeScript + Rust + SQLx**，无需独立后端服务。

## 第一版

- 桌面悬浮按钮：拖动、自动吸附左右边缘、本机位置记忆。
- 工具面板：搜索、收藏、最近使用、内置插件注册、独立插件窗口。
- 设置：默认 MySQL、插件第三方 MySQL（题目查询支持测试／正式两套连接）、自定义全局快捷键和悬浮按钮开关。
- 默认数据库保存应用业务数据、插件设置、收藏和运行记录；两端连接同一数据库即可共享。未配置默认 MySQL 时，这些数据自动保存在本机配置文件中，仍可正常使用。
- 第三方数据源只提供查询。插件生成的数据由插件显式保存到默认数据库；未配置默认数据库时保存到本机。
- 已配置默认 MySQL 后，应用业务数据固定写入 MySQL；数据库断连时需要持久化的操作返回具体错误，不会悄悄改写本机副本。未配置 MySQL 时则使用本机存储。
- 工作区连通检查是框架验收示例，具体业务插件尚未接入。

## 环境准备

- Node.js 20.19+（或 22.12+）及 npm。
- Rust stable（至少 1.90）/ MSVC 工具链。
- Windows：Visual Studio C++ Build Tools、Windows SDK 和 WebView2。
- macOS：Xcode Command Line Tools；发布签名和公证需要对应 Apple 开发者配置。
- 可选的 **MySQL 8.0+**。配置 MySQL 时请先创建数据库；应用自动创建和升级 `wt_` 表。不支持以 MariaDB 替代本版 MySQL。没有 MySQL 也可以直接使用本机存储。

```sh
npm ci
npm run dev
```

如果本机工具链安装在本项目 `.tools` 中（此次开发环境采用的方式），Windows 可使用：

```powershell
npm run dev:local
npm run pack:local
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/tauri-local.ps1 -Action check
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/tauri-local.ps1 -Action test
```

`.tools` 是本机开发工具，不会进入仓库或安装包。其他机器正常安装 Rust 即可。

## 检查与打包

```sh
npm run typecheck
npm test
npm run test:rust
npm run build
npm run pack
```

Windows 安装包：`npm run dist:win`。macOS 上执行 `npm run dist:mac` 生成 DMG。产物位于 `src-tauri/target/release/bundle/`。本机 Windows 构建不代表 macOS 已实机验证。

Apple Silicon（M 系列，包括 M5）可在 GitHub Actions 手动运行 `Build macOS Apple Silicon` 工作流，生成 `aarch64-apple-darwin` 的 DMG 并从工作流 Artifacts 下载。该包未配置 Apple Developer 签名与公证，首次打开可能需要在系统设置中允许。

Windows 测试安装包使用 `npm run dist:win:debug`，产物位于 `src-tauri/target/debug/bundle/nsis/`。打包工具缓存在 `src-tauri/target/.tauri/`，不进入仓库。打包前退出运行中的 WorkTool，避免可执行文件被占用。

Windows 的正式版和测试版均使用图形程序入口，启动时不附带命令行窗口。关闭主面板后悬浮按钮和托盘继续运行，通过托盘菜单「退出桌面工具」结束应用。

重新安装、升级或卸载 WorkTool 都不会删除本机配置。默认数据库连接、每个插件的外部数据库连接、快捷键和悬浮按钮位置保存在应用安装目录之外；卸载器中的清理选项也不会删除这些配置。如需更换配置，请在设置页或插件设置页主动移除。

双屏拖动以鼠标所在屏幕为准：靠近屏幕边缘时按钮保持完整可见，鼠标越过屏幕交界才切换显示器；松手后吸附在所选屏幕的左右边缘。位置按本机物理坐标保存，并兼容不同屏幕缩放比例。

仅查看界面：`npm run dev:web`，访问终端给出的本地地址。浏览器预览无法连接数据库、保存配置或控制桌面窗口，不会模拟操作成功。

## 首次使用

单击悬浮按钮或按全局快捷键，打开独立的应用列表面板。面板提供搜索、最近使用、已固定和全部应用；点击「管理中心」进入主窗口的设置页，点击其他应用在主面板打开该工具。按 Esc 或点击面板外部收起列表。启动应用和单击托盘图标同样打开列表。

「管理中心」始终固定显示；其他应用可以点击图标右上角的星标进行固定或取消固定。最近使用和固定应用沿用默认数据库中的运行记录和收藏。未配置默认数据库时写入本机配置；配置并启用默认数据库后写入 MySQL。

1. 如需多台设备共享应用数据，打开「设置 → 默认数据库」，填写已存在的本地或远程 MySQL；只在本机使用时可以跳过。
2. 「测试连接」只验证连接；「保存并启用」会初始化应用表并保存本机加密配置。默认库账号需要应用表的建表、查询和增删改权限，以及初始化所需的命名锁权限。
3. 远程数据库建议启用 TLS。本版使用 Rustls 内置受信任根证书验证服务器证书和主机名，暂不支持自签名证书、自定义 CA 或跳过验证。
4. 在「设置 → 桌面与快捷键」中点击输入框，直接按下组合键。界面使用 `Ctrl + Shift + Space` 等常用键名显示，快捷键分别保存在本机，用于唤起应用列表。
5. 点击应用右侧的设置按钮，进入**该插件自己的设置页**，配置其第三方数据源；题目数据查询可分别配置测试和正式环境。只有声明需要外部数据源的插件才显示此表单。应用设置页只管理默认数据库和桌面快捷键。建议外部数据库账号只授予 `SELECT` 权限。
6. 使用框架示例测试备注保存、外部查询、结果保存和独立窗口。

切换默认数据源只切换连接，不自动迁移、合并或删除原有数据。配置 MySQL 后，后续应用数据写入 MySQL；移除 MySQL 配置后，后续数据改写本机存储。断连后通过「重连」恢复；设置页始终可用。

## 凭据与公共仓库

连接配置由界面运行时输入。Rust 将**整份连接配置**使用 AES-256-GCM 加密，再写入系统应用配置目录中的 `worktool-config.json`。每次加密使用随机 nonce，密文包含完整性校验；随机密钥通过系统凭据库保存（Windows Credential Store / macOS Keychain）。

配置目录使用 Tauri `app_config_dir()`，通常为 Windows `%APPDATA%/com.worktool.desktop` 或 macOS `~/Library/Application Support/com.worktool.desktop`。该目录位于源码目录外，不随代码提交。窗口位置和快捷键以非敏感偏好保存；收藏、使用记录和插件设置在未配置 MySQL 时也写入同一份本机配置。页面只能获取去除密码的连接资料，密码只在保存和测试时提交给 Rust，不会在加载设置时回传。

不要提交实际配置、密钥、SQL 数据转储或凭据日志。`.gitignore` 已排除本机配置、密钥、构建产物、工具链和测试输出。复制加密配置文件到另一台电脑无法代替重新输入连接配置。系统凭据存储不可用时，应用返回错误，不回退到明文存储。凭据保护不能防御已控制当前登录账号的恶意程序。

## 结构

```text
src/renderer/                  Vue 界面
src/shared/                    界面 API 类型、内置插件清单
src-tauri/src/commands.rs       受控命令与调用窗口权限
src-tauri/src/windows.rs        窗口、悬浮按钮、托盘、快捷键
src-tauri/src/local.rs          本机偏好和加密连接配置
src-tauri/src/database.rs       SQLx 连接池、建表升级、应用存储、外部查询
src-tauri/src/query.rs          第三方查询语法和函数限制
src-tauri/capabilities/         最小前端能力配置
```

## 接入内置插件

1. 在 `src/shared/plugins.ts` 注册插件元信息。只有需要外部查询的插件才设置 `externalDatabase: true`，其专属设置页才会提供外部数据源表单。
2. 在 Rust `models.rs` 的插件清单/校验中同步注册，接入 `commands.rs` 的配置返回与启动恢复。
3. 在 `PluginHost.vue` 按插件 ID 接入组件。可以将多个插件拆为独立目录并做懒加载。
4. 使用 `desktop.pluginGet/Set(id, key, value)` 读写应用数据存储，插件标识作为数据命名空间。
5. 使用 `desktop.pluginQuery(id, sql)` 查询插件的第三方数据源。独立窗口只能访问自身插件 ID，主面板管理内置插件。

第三方查询仅支持一条可解析的 SELECT、受限内置函数和只读事务；禁止写入、文件、变量、注释和锁操作。单次查询最多 200 行、结果最多 1 MB，配置执行超时。SQL 检查用于减少误操作，数据库只读账号仍是权限边界。本版不是第三方不可信插件沙箱，不支持安装外部插件包。

「题目数据查询」会从系统剪贴板识别 `question_id` / `questionId` 和 `scan_req_id` / `scanReqId`。默认通过题目数据接口 `POST /dream-qwen/v1/recognize/GetStudentSingleQuestionData` 查询，测试环境地址为 `https://api.ebag-test.readboy.com/dream-qwen/v1/recognize/GetStudentSingleQuestionData`，正式环境地址去掉 `-test`。接口返回的 `processed_data` 和 `judge_req_resps` 会分别显示；只有 question_id 时只查询预处理数据，填写两个编号时同时查询两类数据。接口返回的 `RequestJson` / `ResponseJson` 会自动解包为 JSON，`CreateTime` / `UpdateTime` 会直接显示时间字符串。查询页保留“数据库查询”方式，可切换到原有外部 MySQL 只读查询。

悬停 JSON 单元格可预览内容，预览支持行号、语法颜色和对象／数组折叠。点击行号右侧的箭头或所在行号区域展开／折叠节点，后续行号保留完整展开时的位置。长文本自动换行，标题和复制按钮固定在预览顶部；拖动右下角可调整预览大小。「复制 JSON」始终复制完整内容，不受折叠影响。

「学生作答图查询」Tab 支持粘贴 JSON、日志或链接，自动提取 `scan_req_id` 和 `homework_id`，也可以手动填写。首次使用在当前 Tab 的「接口认证」配置请求令牌、用户编号、用户类型和 `platform`；JWT 格式令牌可以自动填入用户信息。认证信息沿用本机 AES-GCM 加密配置，令牌不会回传页面或写入代码仓库，正常覆盖安装保留配置。接口请求由 Rust 根据页面顶部选择的测试／正式环境发送到对应固定地址，`mode=0`，`platform` 请求头使用当前环境已保存的设置（默认 `4`，支持 1～10 位数字），不依赖 MySQL 连接。旧版认证配置自动按 `platform=4` 读取，无需重新填写令牌。

顶部的「查询环境」同时控制题目数据库和学生作答图接口，切换 Tab 及点击题目 ID 自动查询时沿用当前环境。切换环境会清空旧结果，并忽略旧请求的迟到响应；输入编号保留。默认测试环境，本机会记住上次选择。现有数据库及接口认证保留在测试环境，正式环境需分别配置数据库连接和接口认证，不借用测试凭据。独立窗口与管理中心均可通过「连接设置」配置两套数据库。正式接口为 `https://api.ebag.readboy.com/smart-homework-machine/v1/correct/student-src-url`，请求 Origin / Referer 同步使用正式域名。两套连接和认证分别加密保存在本机，覆盖安装后保留。

接口认证支持「手动填写」和「粘贴 cURL」两种方式。粘贴或读取剪贴板中的 cURL 后，自动提取 `token`、`user_id`、`user_type` 和 `platform` 四个请求头，确认下方字段后点击「保存认证信息」即可。支持常见 Bash、Windows CMD 和 PowerShell 的引号及续行格式，以及 `-H` / `--header`。缺少字段、重复冲突或格式错误时提示具体请求头，不补用原有凭据；cURL 中的显式请求头优先于令牌解析出的身份信息。只保存四个认证字段，cURL 原文不持久化，保存成功或切换环境后清空。

学生作答图接口失败时，页面显示请求环境、接口地址、查询编号、HTTP 状态及服务端响应正文；业务错误保留业务码、错误详情和追踪编号。网络异常显示底层错误链，便于区分 DNS、连接、证书和超时问题。错误文本按多行显示并可选择复制，较长响应最多显示 8000 个字符；当前令牌和 JSON 中的令牌、密码等认证字段会先隐藏再显示。

查询后可以切换第一面、第二面，默认以 50% 显示有批改结果的 `merged_image_url`，也可查看 OCR 图片（`draw_ocr_image`）和题目框图；无批改结果图时优先显示题目框图。题目框使用每页 `correct_url` 作为底图，以 `question_answer_infos.card_index` 匹配 `student_urls.index`，使用 `question_location.question_location` 中的矩形和 `image_size` 做比例定位；跨页题目的每页坐标分别绘制。点击题框右上角的题目编号会切换到题目数据查询 Tab，携带该题目编号与生成这批图片时的扫描编号，自动查询处理数据和判题结果；旁边的复制图标仍可复制编号。图片支持缩放、双击放大和全屏查看，切换正反面时恢复默认 50%。

图片和题目页码兼容 `0、1` 与 `1、2` 两种格式。根据整份响应中的 `student_urls.index` 和 `card_index` 判断起始值后，统一对应界面上的第一面、第二面，`0` 不再当成缺省值。答题框的 `page_num` 单独判断是否从 `0` 开始，兼容 `card_index` 从 `0` 开始但 `page_num` 从 `1` 开始的响应；缺少 `page_num` 时沿用转换后的题目页码。

大小题结构同时读取 `child_info[].location.blanks_location`，将子题作答框叠加到题目框图并显示 `blank_index`。子题框关联所属父题编号，优先使用框的 `page_num`，其次使用子题 `card_index`，缺省时继承父题页码；与父题或其他子题完全重复的作答框只绘制一次。子题框与父题框重合时使用内侧蓝色虚线和编号显示，避免被红色父题框遮住。

数据库表结构升级使用版本表与数据库命名锁，避免 Windows / Mac 同时初始化。MySQL DDL 不支持完整事务回滚，迁移使用可重入建表，失败后修复权限并重新启用连接。

题目框图默认同时展示红色题框和蓝色答题框，两个图层可独立开关。答题框读取 `question_location.blanks_location`，优先使用每个答题框的 `page_num`，缺省时使用所属题目的 `card_index`，以原图尺寸按比例绘制，缩放时保持对齐；跨页记录中重复的同一答题框只绘制一次。蓝色答题框左上角显示接口返回的 `blank_index`，缺失编号时保留框线。所有图片视图均支持左右箭头翻面，全屏查看时同样可用，翻面保持当前图片类型；对应类型缺图时显示暂无图片。

「题目数据查询」保留记录旁的「重新批改」按钮。在「重批接口设置」中设置当前环境的 host 并保存后，点击记录按钮会直接使用该记录的原始 RequestJson 请求 `POST /v2/recognize/machine/Judge/public`，在同一页面的「重批接口响应」中展示完整 JSON，支持行号、折叠和复制。未设置或留空 host 时默认请求 http://localhost:8993，手动填写并保存后优先使用自定义地址。host 可带路径前缀，测试、正式环境分别保存，沿用应用本机／MySQL 配置存储规则。public 接口不发送 token、user_id、user_type、platform；HTTP、业务和网络错误会显示具体详情。「本次 RequestJson」使用与其他请求文本框一致的整行输入框，支持手动编辑／粘贴和读取剪贴板，执行重批提交当前编辑内容并保留原始大整数。接口响应上方提供「重批渲染」，点击自动跳转到学生作答图查询的重批渲染视图、填入响应并渲染，默认收起 JSON 输入区。自动看图使用本次实际提交请求中的 `stu_paper_image`，按原始页序和图片加载尺寸绘制；没有地址时复用同一扫描的现有图片，或在扫描／作业编号与认证齐全时自动查询图片。缺少编号时保留响应并提示补全，查询成功后自动渲染。未提交的后续编辑不会改变已返回响应所关联的原图。

在「学生作答图查询」查到图片后，图片类型栏提供「重批渲染」，与批改结果图、OCR 图片、题目框图并列。粘贴完整重批响应或其 data 对象，点击「渲染到当前原图」，使用当前学生 `student_urls[].url` 的整页作答原图及 `image_size` 坐标尺寸绘制，不叠加题框或答题框。翻面时保留粘贴内容和渲染结果；重新查询学生或切换环境后清空。JSON 输入和清空渲染按钮在此图片视图内；进入「重批渲染」时展开输入区，再次点击顶部「重批渲染」按钮可收起／展开输入区，收起后保留粘贴内容和试卷上的渲染结果，全屏查看时同样可用。请求接口后的响应在题目数据页展示，可点击响应上方「重批渲染」自动填入，也支持手动复制到此处渲染。

重批渲染读取 `judges[学生][子题].correctProcess.correctPerProcess`，也兼容单学生的 `judge`。若响应有多个学生，可选择对应的结果组。按 `position=[x1,y1,x2,y2]` 在学生原图上绘制绿色虚线框，框右侧使用红色 SVG 曲线绘制教师手写风格的对号、错号、半对（斜线穿过对号长笔画）；符号宽度为整张试卷显示宽度的 3%，符号及其与结果框的间距随图片缩放、窗口变化同比调整，不显示答题空编号。`correctPerProcess[].amendInfo` 是正确答案；错因读取同一学生、子题下 `judgeProcess.judgePerProcess[].reason`，按 `blankId`（缺少时兼容 `boxIndex`）关联，并区分页码。点击右侧空号或图片结果框，在试卷对应位置附近展示正确答案和错因，靠近页底时向上展开；右侧「只看错／半对」旁的「显示／隐藏答案与错因」可展开或收起全部详情。右侧可筛选错误／半对，点击空号切换对应页并定位。每空页码独立兼容 0／1 起始值，缺少坐标或对应页图片时提示数量；无坐标的答案与错因仍可在右侧查看。响应和渲染结果仅保留在当前界面，不自动写回原批改记录。

## 本轮验证

- Windows：前端构建、6 项界面桥接测试、8 项 Rust 测试（包括系统凭据库往返）通过。
- Tauri 原生窗口：主面板、悬浮按钮和独立插件窗口加载正常；已检查连接失败提示、无效快捷键拒绝和有效快捷键保存。
- 原生设置保存使用项目内隔离目录验收。Debug 构建支持 `WORKTOOL_TEST_CONFIG_DIR` 指定测试配置目录；Release 构建忽略此变量，使用系统配置目录。
- 未完成实机验证：真实 MySQL 的建表、读写与跨设备共享；macOS 构建与系统交互；多显示器下的实际拖动和吸附。坐标计算已通过 Rust 测试。
