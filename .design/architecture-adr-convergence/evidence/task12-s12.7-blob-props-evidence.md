# T-1796110003660-39af7968 / step#6（S-1796110003703-3c4165ec）证据：blob 属性测试

- 任务：S3 graph.db schema 与 blob 层（tasks.md §12.7，[可选]）
- 步骤：S-1796110003703-3c4165ec — blob 属性测试（CP-08/09/10）
- 合同要求：Requirements 6.1, 6.2, 6.3, 6.4；design §8 Properties 8-10；
  依赖任务 12.2（已完成）

## 交付物

- `rust_ext/tests/blob_props.rs`（新增，step 白名单内；集成测试二进制，
  lib 以非 cfg(test) 编译）：
  - `property08_blob_dedup_biconditional`（CP-08，100 seeds）：随机源码 +
    随机编码变体（BOM/CRLF/UTF-16LE/末行换行），**双条件两向断言**——
    canonical 相等 ⇒ blob 相等、blob 相等 ⇒ content_hash 相等、以及否定侧
    （不同内容 ⇒ canonical 不等 ⇒ blob 不等）
  - `property09_content_determines_symbols`（CP-09，100 seeds）：同库任意
    调用序列（插入无关解析干扰）后重解析 ⇒ 同一 parse_id 且符号集稳定；
    跨库实例 ⇒ 符号集相同（Req 6.2「任意路径/repo/snapshot」在 B1 下折叠
    为内容等价类，模块披露）
  - `property10_concurrent_parse_exactly_one_row`（CP-10，10 seeds）：随机
    2-6 线程（各自独立连接、同一文件库）并发 ensure_parsed 同一
    (b, l, fp) ⇒ 全部收敛同一 parse_id、blob_parses 恰好一行、符号行数 =
    单次解析产物（无重复写入）
  - LCG 随机化与 CP-23 同款（wrapping_mul 6364136223846793005 +
    1442695040888963407）

## 披露

1. CP-09 的「任意路径/repo/snapshot」在 ensure_parsed 只接收字节与语言
  （Req 6.4/B1）的构造下折叠为「内容等价类」——路径维度由 CP-08 的
  canonical 化承载（BOM/CRLF/编码变体），已在本测试覆盖。
2. CP-10 的并发收敛依赖 busy_timeout=5s（BlobStore::open_with_schema
  防御性设置）+ UNIQUE 三元组落败回读（Existing 路径）；落败方报错重试
  分支（回读失败才 Err）未被本测试触发（属防御性死分支，单写者下不达）。

## 验收证据

- `cargo test --test blob_props`：**3 passed / 0 failed**（6.32s，210 seeds）
- 首跑全绿，无实现修正
- 提交：见 commit ledger s12.7 条目

## 与既有验证的关系

- 12.2 的 13 项单元测试为点验证；本属性测试为随机化验证（CP-08 双条件、
  CP-09 调用序列无关性、CP-10 并发唯一性），两者互补；Req 6.3 的并发语义
  此前由 blob_store::tests::concurrent_ensure_parsed_single_row 单场景覆盖，
  现扩展为 10 seeds × 随机线程数。
