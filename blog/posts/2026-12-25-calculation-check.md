---
title_ja: 式は合ってるのに、答えが違うんですけど
title_en: Right formula, wrong answer
description_ja: ローカルモデルの計算ミス、アプリのほうで見つけるようにしました。
description_en: Local models slip up on arithmetic, so the app now double-checks them.
---

<!-- ja -->
小さめのローカルモデルに計算を頼むと、式はちゃんと書けてるのに、最後の答えだけしれっと間違えることがあるんですよね。

たとえばこれ。

```
(3480 * 27) + (1250 * 14) + 1800 = 92900
```

それっぽい顔してますけど、正解は **113,260** です。けっこう違う。

式が合ってると、つい答えまで信じちゃうんですよね。

## なので、アプリが検算します

v3.4.0 から、返信が終わったらアプリが中の式を計算し直すようにしました。合ってなかったら、返信の下に正しい値を出します。

モデルの返信には手を入れません。横からそっと教えるだけです。

四捨五入や「約」がついた数字は、だいたい合ってれば見逃します。そこまで細かくは言いません。

## できないこともあります

見てるのは「書いてある式と答えが合ってるか」だけです。

- 式そのものが間違ってたら、気づけません
- 変数とか、べき乗とか、単位が混ざった式は飛ばします

だから、何も出てなくても「正しい」とは限らないです。お金の計算とか大事なやつは、式のほうも見てあげてください。

ほかに変わったところは [v3.4.0 のリリースノート](https://github.com/YUMEMl/Noahs-Ark/releases/tag/v3.4.0)にあります。

<!-- en -->
Ask a small local model to do some math and it'll often get the formula right, then quietly fumble the answer.

Like this one:

```
(3480 * 27) + (1250 * 14) + 1800 = 92900
```

Looks fine, right? It's actually **113,260**. Not even close.

When the formula checks out, it's really easy to trust the number too.

## So the app checks the math

Since v3.4.0, the app redoes the equations in a reply once it's finished. If one doesn't add up, you'll see the right value below the reply.

It doesn't touch the reply itself. It just gives you a nudge.

Rounded or "about" numbers get a pass if they're close enough. We're not that picky.

## It can't catch everything

All it checks is whether an equation in the reply matches its answer.

- If the formula itself is wrong, it won't notice
- Variables, powers and mixed units get skipped

So no warning doesn't mean it's right. If it matters, like anything with money, give the formula a look too.

The rest of what changed is in the [v3.4.0 release notes](https://github.com/YUMEMl/Noahs-Ark/releases/tag/v3.4.0).
