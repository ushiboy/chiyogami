# 開発資料インデックス

アプリ名は chiyogami。P0の技術検証、P1のコア基盤、P2の基本Webエディタ、P3のAI連携、P4のゲーム素材機能、P5の共同編集が完了した。各フェーズの結果、残る課題、次に取り組むことは [roadmap](roadmap.md)、確定事項と未決事項は [decisions](decisions.md) にまとめる。作業の進め方は [AGENTS.md](../AGENTS.md) にある。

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
| [testing](testing.md) | テスト戦略・性能計測 |
| [roadmap](roadmap.md) | 各フェーズの結果と課題・次に取り組むこと |
| [decisions](decisions.md) | 決定事項・未決事項 |
| [dogfooding](dogfooding.md) | 試用で見つけた、まだ直していない改善点 |

要件変更時は requirements を更新し、関連設計とテストを追従させる。AIエージェントは実装前に対象REQと受入条件を確認する。未決事項を独断で確定しない。
