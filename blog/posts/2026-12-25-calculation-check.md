---
title_ja: 式は合ってるのに答えが違う、を見つける
title_en: Right formula, wrong answer
description_ja: v3.4.0 で、返信の中の計算が合わないときに正しい値を添えるようにしました。
description_en: Since v3.4.0, the app shows the right value when a calculation in a reply does not add up.
---

<!-- ja -->
小さめのローカルモデルに計算を頼むと、式はちゃんと書けているのに、最後の答えだけ違うことがあります。

たとえばこんな感じです。

```
(3480 * 27) + (1250 * 14) + 1800 = 92900
```

それっぽい数字ですが、正しくは **113,260** です。式が合っているぶん、読み流してしまいがちです。

## アプリ側で計算し直す

v3.4.0 から、返信が終わったあとに中の式をアプリが計算し直すようになりました。合わないものがあれば、返信の下に正しい値を出します。モデルの返信そのものは書き換えません。

四捨五入や「約」がついた値は、誤差の範囲なら間違い扱いしません。

## できないこと

見ているのは、返信に書かれた式と答えが合っているかだけです。

- 式の立て方が間違っていても気づけません
- 変数、べき乗、単位が混ざった式など、読み切れないものは飛ばします

なので「何も出ていない＝正しい」ではないです。大事な計算は、式のほうも見てください。

[v3.4.0 のリリースノート](https://github.com/YUMEMl/Noahs-Ark/releases/tag/v3.4.0)に、ほかの変更点も載せています。

<!-- en -->
Ask a small local model to do some arithmetic and it will often write the right formula, then get only the final number wrong.

For example:

```
(3480 * 27) + (1250 * 14) + 1800 = 92900
```

It looks plausible, but the answer is **113,260**. Because the formula is right, it is easy to read straight past it.

## The app does the sum again

Since v3.4.0, the app recalculates the equations in a reply once it has finished. If one does not add up, the right value appears below the reply. The reply itself is never changed.

Rounded and approximate values are fine as long as they are close enough.

## What it cannot do

It only checks whether an equation written in the reply matches its stated result.

- It cannot tell when the formula itself is wrong
- It skips anything it cannot read in full, such as variables, powers or mixed units

So no warning does not mean the answer is correct. When a number matters, check the formula too.

The [v3.4.0 release notes](https://github.com/YUMEMl/Noahs-Ark/releases/tag/v3.4.0) list the other changes.
