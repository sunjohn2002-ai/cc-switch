# -*- coding: utf-8 -*-
"""存量收拢的**覆盖率实测**：你这台机器上那些行，今天能收几条、收不了的各是因为什么。

为什么要有这个脚本（DEV-PLAN §13.19）：读取器覆盖率是一个**只能从真库问出来**的数——
读码问不出来（"哪些形状真的存在"是数据问题），造夹具也问不出来（夹具是我们想象的形状）。
这个脚本给出的数决定 T-50..T-57 谁先做、也决定预览界面那句话该怎么写。

A-5 / NFR-7 两条纪律（先读这段再跑）：
  * **只读**：真库连同 `-wal` / `-shm` 一起复制到临时目录，脚本打开的是**副本**，
    所以既不改真库，也不跟正在运行的原版抢 WAL 锁；跑完删掉副本。
  * **只打印计数、键名与理由码**。任何 API Key、URL、供应商名、用户名都不出这个进程，
    也不进这份文档、不进 commit。打印出来的东西长这样：`claude url=1 key=0 -> 2`。

一句要紧的 caveat：**这是对读取器规则的 Python 镜像，不是读取器本身。**
逐条对齐了 `ClaudeProjection::of` 会留下的那几个 env 变量名、
`extract_codex_api_key`（`auth.OPENAI_API_KEY` 优先，其次活动 provider 的
`experimental_bearer_token`）与 `extract_codex_base_url`（**只读活动的**
`[model_providers.<active>]`，非活动段落不读）。规则若与 Rust 侧漂移，以 Rust 侧为准，
并回来改这里。真正权威的那个数是应用里 `pool_inventory` 报的那份。

跑法（不参与 CI，也不进构建产物）：

```bash
python -I downstream/tools/measure-provider-coverage.py
```
"""
import json
import os
import shutil
import sqlite3
import sys
import tempfile
import tomllib
from collections import Counter

SRC = os.path.expanduser("~/.cc-switch/cc-switch.db")
# 与 src-tauri/src/downstream/codec.rs 的 READABLE_APP_IDS 对齐
READABLE = {"claude", "codex", "gemini"}
# 与上游 dao/providers_seed.rs 对齐（这里必须是常量表：脚本读的是外来库，
# 拿不到 Rust 侧那份 pub(crate) 清单）
SEED_IDS = {"claude-desktop-official", "codex-official", "grokbuild-official"}
ACCT_INFIX = "-official-acct-"
CARD_APPS = {"github-copilot", "opencode-zen", "kimi-for-coding", "antigravity"}
# 上游 proxy::providers::claude::extract_key 认、但池条目带不走的鉴权形状
# （发 x-api-key 或跨家网关 → 收进池会换请求头，见 codec.rs::classify_missing_claude_key）
NOT_PORTABLE = ("ANTHROPIC_API_KEY", "OPENROUTER_API_KEY", "OPENAI_API_KEY", "GEMINI_API_KEY")
CLAUDE_KNOWN_ENV = {
    "ANTHROPIC_BASE_URL", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL", "ANTHROPIC_CUSTOM_HEADERS", "AWS_BEARER_TOKEN_BEDROCK",
    "API_TIMEOUT_MS", "CLAUDE_CODE_SUBAGENT_MODEL", "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
}
GEMINI_KNOWN_ENV = {"GEMINI_API_KEY", "GEMINI_MODEL", "GOOGLE_GEMINI_BASE_URL",
                    "GEMINI_API_KEY_AUTH_MECHANISM", "GEMINI_SANDBOX"}


def non_empty(value) -> bool:
    return isinstance(value, str) and bool(value.strip())


def active_str(doc: dict, wanted: str) -> str:
    """镜像上游 active_provider_str：活动的 [model_providers.<active>]，退回顶层。"""
    active = doc.get("model_provider")
    if isinstance(active, str):
        providers = doc.get("model_providers")
        if isinstance(providers, dict) and isinstance(providers.get(active), dict):
            value = providers[active].get(wanted)
            if non_empty(value):
                return value
    value = doc.get(wanted)
    return value if non_empty(value) else ""


def main() -> int:
    if not os.path.exists(SRC):
        print("no database at the expected path; nothing measured")
        return 1

    tmp = tempfile.mkdtemp(prefix="ccswitch-ro-")
    for suffix in ("", "-wal", "-shm"):
        if os.path.exists(SRC + suffix):
            shutil.copy2(SRC + suffix, os.path.join(tmp, "cc-switch.db" + suffix))
    print(f"copied db(+wal/shm) to a temp dir; the real one is only read: {tmp}")

    conn = sqlite3.connect(os.path.join(tmp, "cc-switch.db"))
    conn.row_factory = sqlite3.Row
    rows = conn.execute("SELECT id, app_type, settings_config, meta FROM providers").fetchall()
    print(f"rows = {len(rows)}; upstream user_version = "
          f"{conn.execute('pragma user_version').fetchone()[0]}")

    per_app, official_codes = Counter(), Counter()
    shape, why, lost = Counter(), Counter(), Counter()
    readable = refused = 0

    for row in rows:
        app = row["app_type"] or "?"
        per_app[app] += 1
        ident = row["id"] or ""
        cfg = _json(row["settings_config"])
        meta = _json(row["meta"])
        category = str(meta.get("category") or "") if isinstance(meta, dict) else ""

        if ident in SEED_IDS or ACCT_INFIX in ident or category == "official" or app in CARD_APPS:
            # 与 Rust 侧 OfficialRule 四个码同一套分类（这里只做计数）
            if ident in SEED_IDS:
                official_codes["OFFICIAL_SEED_ID"] += 1
            elif ACCT_INFIX in ident:
                official_codes["OFFICIAL_ACCOUNT_CARD"] += 1
            else:
                official_codes["OFFICIAL_FOR_APP / OFFICIAL_CATEGORY"] += 1
            continue
        if app not in READABLE:
            refused += 1
            shape[(app, "no-reader", "-")] += 1
            continue

        env = cfg.get("env") if isinstance(cfg.get("env"), dict) else {}
        url = key = False
        if app == "claude":
            url = non_empty(env.get("ANTHROPIC_BASE_URL"))
            key = non_empty(env.get("ANTHROPIC_AUTH_TOKEN")) or non_empty(
                env.get("AWS_BEARER_TOKEN_BEDROCK"))
            known = CLAUDE_KNOWN_ENV
            extra = [name for name in env if name not in known]
            if extra:
                lost["claude.env.<unmodelled-key>"] += 1
        elif app == "gemini":
            url = non_empty(env.get("GOOGLE_GEMINI_BASE_URL"))
            key = non_empty(env.get("GEMINI_API_KEY"))
            known = GEMINI_KNOWN_ENV
            extra = [name for name in env if name not in known]
            if extra:
                lost["gemini.env.<unmodelled-key>"] += 1
        else:  # codex
            doc = None
            raw = cfg.get("config")
            if non_empty(raw):
                try:
                    doc = tomllib.loads(raw)
                except Exception:
                    doc = None
                    lost["codex.config.<unparsable>"] += 1
            if isinstance(doc, dict):
                url = bool(active_str(doc, "base_url"))
                key = bool(_codex_key(cfg, doc))
        shape[(app, "url" if url else "no-url", "key" if key else "no-key")] += 1
        if url and key:
            readable += 1
            continue
        refused += 1
        if not url and not key:
            why[f"{app}.NO_STATIC_KEY"] += 1
        elif not url:
            why[f"{app}.NO_ADDRESS"] += 1
        else:
            hit = next((name for name in NOT_PORTABLE if non_empty(env.get(name))), None)
            why[f"{app}.{hit or 'NO_STATIC_KEY'}"
                + (" -> KEY_SHAPE_NOT_PORTABLE" if hit else "")] += 1

    _report(per_app, official_codes, shape, why, lost, readable, refused, len(rows))
    conn.close()
    shutil.rmtree(tmp, ignore_errors=True)
    print("\ntemp copy removed. nothing identifying was printed above.")
    return 0


def _json(text):
    try:
        value = json.loads(text or "{}")
        return value if isinstance(value, dict) else {}
    except Exception:
        return {}


def _codex_key(cfg: dict, doc: dict) -> str:
    auth = cfg.get("auth")
    if isinstance(auth, dict) and non_empty(auth.get("OPENAI_API_KEY")):
        return auth["OPENAI_API_KEY"]
    return active_str(doc, "experimental_bearer_token")


def _report(per_app, official_codes, shape, why, lost, readable, refused, total) -> None:
    print("\nper-agent row counts (* = has a reader today):")
    for app, count in per_app.most_common():
        print(f"   {'*' if app in READABLE else ' '} {app:<22} {count}")
    print("\nofficial cards excluded, by rule:")
    for code, count in official_codes.most_common():
        print(f"   {code:<34} {count}")
    print("\nreadable-row shapes (what the reader sees per row):")
    for (app, url_, key_), count in sorted(shape.items()):
        print(f"   {app:<10} {url_:<7} {key_:<7} -> {count}")
    print("\nrefusals, by the code the UI would show:")
    for code, count in why.most_common():
        print(f"   {code:<52} {count}")
    print("\nfields a PoolEntry cannot carry today (Loses):")
    for name, count in lost.most_common():
        print(f"   {name:<34} {count}")
    print(f"\nTOTAL rows={total}  adoptable={readable}  refused={refused}  "
          f"(+{sum(official_codes.values())} official)")


if __name__ == "__main__":
    sys.exit(main())
