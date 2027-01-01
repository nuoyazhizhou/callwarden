# 隔离验收规程

使用 tokenslim run git 复核所有输入。验证每卡必需的 inputs.json 条目，换行差异按原始字节与 Git 对象分列。无关卡输入不作为阻塞条件。使用 tokenslim run python -B、tokenslim run cargo 和显式 cw.exe，禁止裸脚本启动。实验必须在私有副本，生产 daemon 仅允许当前卡正常治理。原始数据目录不写入。新证据逐 AC 按 test-cw 流程生成。自动化执行先收集再运行，required 非空、逐名等于收集与执行通过集、退出 0、无跳过或预期失败、无漏项和重复、JUnit 与日志一致。负控按预设拒绝结果判定。记录首次失败，不重试刷绿。

## DEP

固定任务合同与步骤、版本、身份条件、同工作区和未完成合成 provider，使用全新合成 ID。禁止对真实 G3、E2E、旧叶试领。每组保留请求形状、脱敏回执、contract-show、status、next-action、prerequisites、实际 claim 及事件/指派前后对照。只在隔离实例用受支持接口进行合成建单及领取。不得人工修改 DB。用已有测试夹具作独立对照，禁止将测试预置声明当成公开接口写入成功。

- D1 无依赖对照。证实权限、绑定和 claim 路径有效。
- D2 只在 description 第一行放 blocked-by，D3 只填 envelope.dependencies，D4 两者同填。比较是否接受、保存、投影、真正拦截。查明公开创建或后续声明入口是否存在，遇拒绝保留实际阶段和错误。
- D5 复用原生硬依赖和信息性声明测试，区分开关、未完成、已完成、回退及跨区。受支持接口若可声明，补公开路径正反控，否则展示缺口和独立夹具证据。严禁从 READY 单独推导可执行。
- D6 核对 applied 与 closed 规则以及公开入口和夹具差异。给出最小修复点、历史兼容、负例和回滚。实际差异为调查结果，未能建立可达正控或没有复现数据时不得关单。

使用 tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib -- --list 定位 prerequisites 及 task_collab_tests_prerequisites 节点，逐名 -- --exact 运行，保留机器解析结果。报告列出一次性实验的完整私有启动及重放命令、二进制和证据。只交诊断，不宣称已修复。

## EV

- E1 命令 tokenslim run python -B scripts/verify_frozen_evidence.py --manifest <文件> --expected-sha256 <外部可信摘要> --json。单次仅校验一份原始清单，以其父目录为边界，先校验清单原始字节，不从待验清单自行赋信。仅支持 inputs.json 的三个明确 schema，分别读取 pinned_files + size、files + bytes、evidence_files 路径映射。校验声明数和每项 SHA256。无需网络、第三方依赖、自动查找或写入。
- E2 固定 JSON 字段包含 schema、清单摘要、总数、匹配数、问题列表和判定。按相对路径排序，禁止输出原文、秘密或绝对路径。退出 0 仅全量一致，1 为可确定的缺件或内容差异，2 为不可信输入、格式、安全边界、读取或并发错误，混合时 2 优先。不能将清单外文件擅自计为失败。
- E3 树外合成全绿、缺失、同长篡改、截断、清单摘要漂移、错型、重复 JSON 键及规范路径别名、超界路径、符号链接和 Windows 重解析点、空表、非法摘要、并发变化、不可读、未知版本及重复运行。所有异常 fail closed。文件内容分块读取，前后核路径与文件身份，测试构造只限本卡临时区。不得为驱动开系统权限。
- E4 用冻结清单和原件的只读副本，与独立逐项比对结果交叉验证。规划观察见 inputs.json observed，每行依次为路径、条数、不符数、不符样例、缺件数和缺件样例。CLI 55、G1 79、ADOPT 228 个声明项。独立复算当前状态，禁止按路径写死答案。补录及冻结后的同路径改动另列，不修改原件，不裁定旧卡。真实差异被准确检出是工具正向验收，不能据此签发旧证据通过结论。

## B6-BIN

- B1 复核 B6-P 的 required.json、delta.json、source_summary.json 和旧 current.xml。机器提取 inputs.json 中 skip_map 各非空 matched，按文件、类名、函数名逐项对齐。13 项分组依次为 D2 3 项、D3 2 项、HTTP compat 3 项、index job 3 项、MCP 并发 2 项。历史 test_mcp_audit_report_exists 只登记退役与替代关系，现有三方对账不能代替历史报告原件。
- B2 使用本卡工作树的 rust_ext/target 作独占 CARGO_TARGET_DIR。tokenslim run cargo build --locked --release --manifest-path rust_ext/Cargo.toml --bin cw-daemon。先核 FastMCP 和私有 endpoint 夹具，逐名验证进程实际使用该工作树 rust_ext/target/release/cw-daemon.exe，D2/D3 在导入时设置路径。记录编译器、依赖、进程路径与文件摘要。不得走用户目录现成二进制或连接真实 HOME。D2 计时避开并行编译干扰，保持原阈值。
- B3 先 tokenslim run python -B -m pytest <13个精确nodeid> --collect-only -q -p no:cacheprovider，再同集合 -v --junitxml=<本轮绝对路径>。各组进程隔离可分别运行后合并逐名核对。保留启动、退出及清理自有进程的回执。任一未通过必须阻塞，禁止改测试和现场安装。结论限当前版本 13 项。旧 110 清单、F401 历史 JUnit、旧运行参数、历史环境和旧 MCP 报告仍独立列明，不覆盖旧结论。
