# ブログ

`posts/` に Markdown を1つ置いて main に入れると、GitHub Pages に公開されます。HTML は公開時に作るので、コミットしません。

```sh
bun blog/build.ts      # site/blog/ に出力
bun test tests/blog.test.ts
```

## 記事の形

ファイル名は `YYYY-MM-DD-english-words.md`。これがそのまま URL になります。

```md
---
title_ja: 日本語の題
title_en: English title
description_ja: 一覧に出る一文
description_en: One sentence for the list
---

<!-- ja -->
日本語の本文

<!-- en -->
English body
```

生の HTML は文字として表示されます。リンクは `https://`、相対パス、`#` だけ使えます。

## 書き方

- ラフに、短く。日本語で 400〜900 字くらい。開発メモを人に話す感じで書く。
- 1記事に話は1つ。題材はリリース、直した不具合、使い方のコツ、設計の理由など。
- 書いてよいのは、このリポジトリのコード、CHANGELOG、リリースノートで確かめられることだけ。数値、体験談、利用者の声、今後の予定を作らない。
- 未リリースの変更は、使えるものとして書かない。未修正の脆弱性は書かない。
- できないことも書く。宣伝文句や大げさな表現は使わない。
- 個人名、メールアドレス、PC のパス、鍵は書かない。
- 英語は直訳でなくてよいが、内容は日本語と揃える。
- 過去の記事と同じ話はしない。書くことがなければ、書かない。
