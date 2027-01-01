# 開発資料インデックス

作業の進め方は [AGENTS.md](../AGENTS.md) にある。関数の構成やテストの内容など、コードを見れば分かることはここに書かない。

| 資料 | 内容 |
|---|---|
| [overview](overview.md) | 目的・対象範囲 |
| [requirements](requirements.md) | 要件と受入条件 |
| [architecture](architecture.md) | 責務と依存方向・技術の選択・静的配信 |
| [data-model](data-model.md) | データモデル |
| [editor-core](editor-core.md) | 描画・履歴・チェックなど編集の規則、エラーの種別 |
| [ai-integration](ai-integration.md) | MCP・WebMCP・CLI |
| [file-format](file-format.md) | 保存・入出力 |
| [ui-design](ui-design.md) | UI・操作 |
| [testing](testing.md) | テストの置き場所・実機と外部ソフトでの検証・計測・AIの試用 |
| [roadmap](roadmap.md) | 次に取り組むこと・残課題 |
| [decisions](decisions.md) | 決定事項・未決事項 |
| [dogfooding](dogfooding.md) | 試用で見つけた、まだ直していない改善点 |

要件変更時は requirements を更新し、関連設計とテストを追従させる。AIエージェントは実装前に対象REQと受入条件を確認する。未決事項を独断で確定しない。
