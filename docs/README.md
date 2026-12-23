# 開発資料インデックス

プロジェクト名は chiyogami。本資料は初期設計案であり、実装済みの部分は各資料にその旨を書く。現在はP0の途中で、作業の進め方は [AGENTS.md](../AGENTS.md) にある。

| 資料 | 内容 |
|---|---|
| [overview](overview.md) | 目的・対象範囲 |
| [requirements](requirements.md) | 要件と受入条件 |
| [architecture](architecture.md) | 技術構成・依存方向 |
| [data-model](data-model.md) | データモデル |
| [editor-core](editor-core.md) | Rust コア設計 |
| [ai-integration](ai-integration.md) | MCP・WebMCP・CLI |
| [file-format](file-format.md) | 保存・入出力 |
| [ui-design](ui-design.md) | UI・操作 |
| [testing](testing.md) | テスト戦略 |
| [roadmap](roadmap.md) | 開発順序 |
| [decisions](decisions.md) | 決定事項・未決事項 |

要件変更時は requirements を更新し、関連設計とテストを追従させる。AIエージェントは実装前に対象REQと受入条件を確認する。未決事項を独断で確定しない。
