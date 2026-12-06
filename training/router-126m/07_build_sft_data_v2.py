#!/usr/bin/env python3
"""
Track 2 v2 Step v2-3.1: High-Purity Multi-Turn + Contrastive Code + Enhanced 4-Class Router SFT Builder.

Targets ~3,400 Train / ~300 Val examples (all <= 1536 tokens, ChatML format):
  1. Multi-Turn Dialogue & Local-Doc RAG (~35%: Train 1,200 / Val 110)
     - 2-4 turn realistic conversations (greeting -> QA -> follow-up -> topic switch) to eliminate
       single-turn assistant-copy degeneration observed in v1.
     - 300-950 token `<local_document>` grounded RAG examples to exercise 2048-ctx attention.
  2. Contrastive Code Strengthening (~30%: Train 1,000 / Val 130 + held-out `code_contrast_val_8.jsonl`)
     - Rust / Python / TypeScript / C++ contrastive pairs (sum vs sum_squares, filter_even vs filter_odd
       vs filter_positive vs filter_negative, min vs max, etc.) + 2-turn code refinement dialogues.
  3. 4-Class Intent Router Strengthening (~35%: Train 1,200 / Val 60 = v1 `router_val_60.jsonl`)
     - Explicit boundary definitions in SYS_ROUTER_V2 + contrastive rag-vs-agent & code-vs-agent pairs.
     - Strict zero-leak check against `eval/router_val_60.jsonl`
       (exact normalized overlap == 0 AND char-bigram Jaccard >= 0.72 overlap == 0).
"""
from __future__ import annotations

import json
import random
import re
from collections import Counter
import os
from pathlib import Path
from typing import Any

from tokenizers import Tokenizer

ROOT = Path(os.environ.get("NOAHS_ARK_WORK_DIR", str(Path(__file__).resolve().parent)))
TOK_JSON = ROOT / "tokenizer" / "tokenizer.json"
SFT_DIR = ROOT / "sft"
V1_ROUTER_VAL = Path(os.environ.get("NOAHS_ARK_ROUTER_VAL", str(ROOT / "eval" / "router_val_60.jsonl")))

SYS_CHAT_JA = "あなたは簡潔で正確な日本語・英語の軽量AIアシスタントです。"
SYS_CHAT_EN = "You are a concise and accurate AI assistant."
SYS_CODE = "あなたは簡潔なプログラミング支援アシスタントです。Rust・Python・TypeScript・C++の正確なコードを返してください。"
SYS_RAG = "あなたは文書根拠に基づいて回答するアシスタントです。与えられた<local_document>の内容のみから簡潔に答え、記載がない場合は「記載がありません」と回答してください。"
SYS_ROUTER_V1 = (
    'あなたはllm-desktopの意図ルーターです。ユーザー入力を分類し、'
    '{"route":"chat"|"code"|"rag"|"agent"}のJSONのみを1行で出力してください。'
)
SYS_ROUTER_V2 = (
    'あなたはllm-desktopの意図ルーターです。入力を次の4クラスに分類し、{"route":"chat"|"code"|"rag"|"agent"}のJSONのみを1行で出力してください。\n'
    '- chat: 一般会話、挨拶、知識質問、言い換え、文章作成、アイデア相談\n'
    '- code: コード実装、バグ修正、SQL/正規表現/コマンド文例の作成、設計・リファクタ相談\n'
    '- rag: 保存済みPDF、議事録、仕様書、マニュアル、社内Wiki、Obsidian等の手元文書の検索・参照・引用\n'
    '- agent: コマンド実行、テスト/ビルド実行、ファイル作成・編集・削除、Git操作、Web検索・外部取得、予定登録等の実アクション'
)


def norm_key(text: str) -> str:
    return re.sub(r"\s+", " ", text.strip().lower())


def char_bigrams(text: str) -> set[str]:
    s = re.sub(r"\s+", "", text.strip().lower())
    if len(s) < 2:
        return {s}
    return {s[i : i + 2] for i in range(len(s) - 1)}


def jaccard_sim(a: str, b: str) -> float:
    ba, bb = char_bigrams(a), char_bigrams(b)
    if not ba or not bb:
        return 0.0
    return len(ba & bb) / float(len(ba | bb))


def render_chatml(messages: list[dict[str, str]]) -> str:
    parts = []
    for m in messages:
        parts.append(f"<|im_start|>{m['role']}\n{m['content']}<|im_end|>")
    return "\n".join(parts)


# =============================================================================
# 1. Multi-Turn Dialogue, Basic Chat, and Local-Doc RAG (Train 1,200 / Val 110)
# =============================================================================
def build_multiturn_and_rag(rng: random.Random) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    train_items: list[dict[str, Any]] = []
    val_items: list[dict[str, Any]] = []

    # Shared pools for clean multi-turn composition (strictly split between Train & Val)
    greetings_tr = [
        ("こんにちは！", "こんにちは！何かお手伝いできることはありますか？"),
        ("おはようございます。", "おはようございます！今日もよろしくお願いします。ご用件をどうぞ。"),
        ("こんばんは。", "こんばんは！本日はどのようなご相談でしょうか？"),
        ("やあ、調子はどう？", "良好です！質問やコード作成など何でも聞いてください。"),
        ("こんにちは！自己紹介を短くお願いします。", "こんにちは！私は約126Mパラメータ・2048トークン対応のゼロから学習された独自SLMアシスタントです。日本語・英語の対話、コード作成、意図ルーティングをお手伝いします。"),
        ("あなたは誰ですか？", "私は純粋PyTorchと独自32kトークナイザでゼロから構築された126Mパラメータの軽量AIアシスタントです。"),
        ("自己紹介してください。", "約126Mパラメータのローカル動作向け独自AIアシスタントです。簡潔な質問応答、Rust/Python/TypeScript/C++のコード補助、文書参照に対応しています。"),
        ("お疲れ様です。", "お疲れ様です！何かお手伝いしましょうか？"),
    ]
    greetings_va = [
        ("こんにちは、今日もよろしく。", "こんにちは！こちらこそよろしくお願いします。何かお手伝いしましょうか？"),
        ("簡単にあなたの紹介をして。", "私は約126Mパラメータ・2048トークン長対応のゼロから構築された軽量AIアシスタントです。"),
        ("こんばんは、少し質問いいですか？", "こんばんは！もちろんです、何でもどうぞ。"),
    ]

    qa_bank = [
        ("HTTPとHTTPSの違いを1文で教えて。", "HTTPSはHTTP通信をTLS/SSLで暗号化し、盗聴や改ざんを防ぐプロトコルです。",
         "TLSの役割をもう少し短く補足して。", "TLSは通信相手の認証とデータ暗号化を担い、中間者攻撃を防ぎます。"),
        ("TCPとUDPの違いは何ですか？", "TCPは到達確認と順序保証がある高信頼通信で、UDPは確認を省いて低遅延を優先する通信です。",
         "ゲームや音声通話でUDPが使われやすい理由は？", "再送待ちによる遅延を避け、リアルタイム性を優先できるためです。"),
        ("Gitのcommitとpushの違いは？", "commitはローカルリポジトリに変更を記録し、pushはその履歴をリモートリポジトリへ送信します。",
         "ローカルで直前のcommitメッセージだけ直すコマンドは？", "`git commit --amend` で直前のコミットメッセージを修正できます。"),
        ("Rustの所有権とは何ですか？", "各値に唯一の所有者を定め、所有者がスコープを抜けたときに自動でメモリを解放する安全性機構です。",
         "GCがないのにメモリ安全な理由は？", "所有権と借用ルールをコンパイル時に静的検証するため、実行時GCなしで解放漏れや二重解放を防げます。"),
        ("Pythonのリストとタプルの違いは？", "リストは要素を変更できるミュータブル型で、タプルは作成後に変更できないイミュータブル型です。",
         "辞書のキーに使えるのはどちら？", "ハッシュ可能なイミュータブル型であるタプル（要素も不変な場合）が使えます。"),
        ("TypeScriptを使う利点は何ですか？", "静的型チェックにより実行前に型エラーを検出でき、IDE補完やリファクタリングが安全になります。",
         "実行時のオーバーヘッドはありますか？", "型情報はコンパイル時に消去されて通常のJavaScriptになるため、実行時オーバーヘッドはありません。"),
        ("C++の参照とポインタの違いは？", "参照は初期化必須でnullにならず再束縛できませんが、ポインタはnullptrを取れ指し先も変更できます。",
         "安全性を優先するならどちらを使うべき？", "nullが不要なら参照（特に`const T&`）を優先すると安全性が高まります。"),
        ("KVキャッシュの役割を教えて。", "自己回帰生成時に過去トークンのKeyとValueを保持し、毎ステップの再計算を省いて推論を高速化します。",
         "長文になるほどVRAM消費が増える理由は？", "系列長に比例して全層のKey・Valueテンソルをメモリに保持し続けるためです。"),
        ("量子化（Quantization）とは？", "モデルの重みをFP16などから8bitや4bitへ低精度化し、メモリ使用量と推論速度を改善する技術です。",
         "Q8_0量子化のメリットは？", "FP16比でサイズを約半分に抑えつつ、精度劣化をほぼゼロに保てる点です。"),
        ("Dockerコンテナの利点は何ですか？", "アプリと依存環境を隔離してパッケージ化でき、開発環境と本番環境の差異を減らせます。",
         "仮想マシンより起動が速い理由は？", "ホストOSのカーネルを共有し、ゲストOS全体をブートしないためです。"),
        ("REST APIとは何ですか？", "HTTPメソッド（GET/POST/PUT/DELETE等）でリソースを操作する設計スタイルのWeb APIです。",
         "冪等性（べきとうせい）があるメソッドの例は？", "GET、PUT、DELETEは同じリクエストを繰り返しても結果が変わらない冪等なメソッドです。"),
        ("データベースのインデックスとは？", "特定列の値をB-Tree等で整理して保持し、検索を高速化するデータ構造です。",
         "インデックスを増やしすぎるとどうなる？", "INSERTやUPDATE時のインデックス更新コストとストレージ使用量が増えます。"),
        ("プロセスとスレッドの違いは？", "プロセスは独立したメモリ空間を持ち、スレッドは同一プロセス内のメモリを共有する軽量な実行単位です。",
         "マルチスレッドで注意すべき問題は？", "共有メモリへの同時書き込みによるデータ競合やデッドロックに注意が必要です。"),
        ("ハッシュ関数とは何ですか？", "任意長の入力から固定長のハッシュ値を一方向に算出する関数です。",
         "パスワード保存に生のSHA-256だけでは不十分な理由は？", "計算が速すぎるため総当たり攻撃に弱く、ソルト付きのArgon2やbcryptを使う必要があります。"),
        ("DNSの役割を1文で説明して。", "ドメイン名をIPアドレスへ変換し、人間が覚えやすい名前でサーバーに接続できるようにする仕組みです。",
         "DNSの応答を高速化するために使われる仕組みは？", "TTL（有効期限）に基づくDNSキャッシュが各層のサーバーやOSで利用されます。"),
        ("RAGとはどんな仕組みですか？", "外部文書から関連箇所を検索してプロンプトへ補完し、根拠ある回答を生成する手法です。",
         "ファインチューニングと比べた利点は？", "モデルを再学習せずに最新文書や社内資料を即座に反映でき、出典も示しやすい点です。"),
        ("SFT（教師あり微調整）の目的は？", "事前学習済みモデルに指示と望ましい応答のペアを学習させ、対話やタスク追従能力を引き出すことです。",
         "プロンプト部分をLossからマスクする理由は？", "モデルがユーザーの質問文ではなくアシスタントの応答生成のみを学習するためです。"),
        ("過学習（Overfitting）とは何ですか？", "訓練データに過剰適合し、未知の検証データに対する汎化性能が落ちる現象です。",
         "代表的な対策を2つ挙げて。", "データ量の拡充・重複除去と、Weight DecayやEarly Stoppingの適用です。"),
        ("非同期処理（async/await）の用途は？", "ネットワークやディスクI/O待ちの間にスレッドを止めず、他の処理を並行実行するために使います。",
         "CPU負荷の高い計算にも有効ですか？", "単一スレッドのイベントループではCPU計算がブロックするため、マルチスレッドや並列プールが必要です。"),
        ("Linuxのgrepとrgの違いは？", "grepは標準の行検索ツールで、ripgrep（rg）はRust製で.gitignoreを自動考慮し高速に再帰検索できます。",
         "大文字小文字を無視するオプションは？", "どちらも `-i` オプションで大文字・小文字を区別せず検索できます。"),
        ("Perplexity（PPL）とは何の指標ですか？", "言語モデルが次のトークンをどれだけ正確に予測できるかを示す指標で、低いほど高精度です。",
         "語彙サイズが違うモデル同士でPPLを単純比較できる？", "トークン粒度が異なるため単純比較はできず、文字あたりまたはバイトあたりのLoss（BPB）で見る必要があります。"),
        ("SSHは何のために使いますか？", "ネットワーク越しに別マシンへ暗号化して安全にリモートログインやコマンド実行をするために使います。",
         "パスワード認証より推奨される方式は？", "Ed25519などの公開鍵認証を使い、パスワードログインを無効化するのが推奨です。"),
        ("GGUFフォーマットとは何ですか？", "llama.cpp系推論エンジン向けの、量子化重み・語彙・メタデータを1ファイルに収めたモデル形式です。",
         "単一ファイルにまとまっている利点は？", "mmapによる高速ロードや配布・バージョン管理が非常に簡単になります。"),
        ("キャッシュメモリの目的は何ですか？", "頻繁に参照するデータをCPUに近い高速メモリへ一時保持し、メインメモリ待ちを減らすことです。",
         "キャッシュヒット率を上げるコードの工夫は？", "配列を連続アクセスするなど空間的・時間的局所性を高めるデータ配置が有効です。"),
    ]
    val_qa_idx = {3, 8, 13, 18, 22}

    closings = [
        ("ありがとう、よくわかりました！", "どういたしまして！他にも気になる点があればいつでも聞いてください。"),
        ("助かりました、ありがとうございます。", "お役に立てて良かったです。また何かあればお声がけください。"),
        ("なるほど、了解です！", "了解しました！次の質問があればどうぞ。"),
        ("わかりやすい説明をありがとう。", "ありがとうございます！引き続き何かあればお知らせください。"),
    ]

    # Topic-switch mini-tasks for 2nd/3rd turns (forces model to track current user turn, NEVER copy turn 1!)
    def make_mini_task(r: random.Random, is_val: bool) -> tuple[str, str]:
        kind = r.randint(0, 4)
        if kind == 0:
            a = r.randint(10, 90) if not is_val else r.randint(91, 150)
            b = r.randint(5, 80) if not is_val else r.randint(81, 140)
            return f"話が変わりますが、{a} + {b} はいくつですか？数値のみで答えてください。", str(a + b)
        if kind == 1:
            nums = r.sample(range(1, 90) if not is_val else range(91, 199), k=4)
            return f"別の質問です。{', '.join(map(str, nums))} を昇順にカンマ区切りで並べてください。", ", ".join(map(str, sorted(nums)))
        if kind == 2:
            names_tr = [("佐藤健", 29, "東京", "開発者"), ("鈴木花", 33, "大阪", "設計者"), ("高橋蓮", 25, "福岡", "学生"), ("伊藤葵", 38, "札幌", "講師"), ("渡辺翔", 31, "名古屋", "研究者"), ("中村凛", 27, "京都", "編集者")]
            names_va = [("小林陸", 34, "仙台", "エンジニア"), ("加藤結衣", 26, "広島", "デザイナー")]
            nm, ag, ct, rl = r.choice(names_va if is_val else names_tr)
            return (
                f"ついでに次の情報をname, age, city, roleのJSONにしてください：{nm}（{ag}歳、{ct}在住、{rl}）",
                json.dumps({"name": nm, "age": ag, "city": ct, "role": rl}, ensure_ascii=False),
            )
        if kind == 3:
            tr_p = [("処理が完了しました。", "The process is complete."), ("ファイルを保存しました。", "I saved the file."), ("テストはすべて成功しました。", "All tests passed."), ("メモリ使用量を削減します。", "We will reduce memory usage.")]
            va_p = [("設定を更新しました。", "I updated the settings."), ("ビルドに成功しました。", "The build succeeded.")]
            ja, en = r.choice(va_p if is_val else tr_p)
            return f"話題を変えますが、次を英語に訳してください：{ja}", en
        # kind == 4: short code follow-up inside chat
        if not is_val:
            return "Rustで整数が偶数か判定する1行関数is_evenを書いてください。", "```rust\npub fn is_even(n: i32) -> bool { n % 2 == 0 }\n```"
        return "Pythonで整数が奇数か判定する1行関数is_oddを書いてください。", "```python\ndef is_odd(n: int) -> bool:\n    return n % 2 != 0\n```"

    # 1A. Build 2-4 Turn Multi-Turn Conversations (Train 800 / Val 70)
    tr_qas = [qa_bank[i] for i in range(len(qa_bank)) if i not in val_qa_idx]
    va_qas = [qa_bank[i] for i in range(len(qa_bank)) if i in val_qa_idx]

    for split_name, target_n, g_pool, q_pool, is_val in (
        ("train", 800, greetings_tr, tr_qas, False),
        ("val", 70, greetings_va, va_qas, True),
    ):
        dest = val_items if is_val else train_items
        seen_mt: set[str] = set()
        attempts = 0
        while len([x for x in dest if x["sub"] == "multiturn"]) < target_n and attempts < target_n * 15:
            attempts += 1
            pattern = attempts % 4
            msgs: list[dict[str, str]] = [{"role": "system", "content": SYS_CHAT_JA}]
            if pattern == 0:
                # 3 turns: Greeting -> QA -> Follow-up
                gu, ga = rng.choice(g_pool)
                q1, a1, q2, a2 = rng.choice(q_pool)
                msgs.extend([
                    {"role": "user", "content": gu}, {"role": "assistant", "content": ga},
                    {"role": "user", "content": q1}, {"role": "assistant", "content": a1},
                    {"role": "user", "content": q2}, {"role": "assistant", "content": a2},
                ])
            elif pattern == 1:
                # 3 turns: Greeting -> QA -> Topic-Switch Mini-Task (anti-copy!)
                gu, ga = rng.choice(g_pool)
                q1, a1, _, _ = rng.choice(q_pool)
                tu, ta = make_mini_task(rng, is_val)
                msgs.extend([
                    {"role": "user", "content": gu}, {"role": "assistant", "content": ga},
                    {"role": "user", "content": q1}, {"role": "assistant", "content": a1},
                    {"role": "user", "content": tu}, {"role": "assistant", "content": ta},
                ])
            elif pattern == 2:
                # 4 turns: Greeting -> QA -> Follow-up -> Closing
                gu, ga = rng.choice(g_pool)
                q1, a1, q2, a2 = rng.choice(q_pool)
                cu, ca = rng.choice(closings)
                msgs.extend([
                    {"role": "user", "content": gu}, {"role": "assistant", "content": ga},
                    {"role": "user", "content": q1}, {"role": "assistant", "content": a1},
                    {"role": "user", "content": q2}, {"role": "assistant", "content": a2},
                    {"role": "user", "content": cu}, {"role": "assistant", "content": ca},
                ])
            else:
                # 2 turns: Topic A QA -> Completely Different Topic B Mini-Task
                q1, a1, _, _ = rng.choice(q_pool)
                tu, ta = make_mini_task(rng, is_val)
                msgs.extend([
                    {"role": "user", "content": q1}, {"role": "assistant", "content": a1},
                    {"role": "user", "content": tu}, {"role": "assistant", "content": ta},
                ])
            sig = norm_key("||".join(m["content"] for m in msgs if m["role"] == "user"))
            if sig in seen_mt:
                continue
            seen_mt.add(sig)
            dest.append({"category": "chat_mt", "sub": "multiturn", "messages": msgs})

    # 1B. Single-Turn High-Purity Chat, Self-Intro, QA, JSON Extraction (Train 240 / Val 24)
    single_chat_tr = [
        (SYS_CHAT_JA, u, a) for u, a in greetings_tr
    ] + [
        (SYS_CHAT_EN, "Hello! Who are you?", "Hello! I am a 126M-parameter AI assistant trained from scratch with a 2048-token context window."),
        (SYS_CHAT_EN, "Good morning!", "Good morning! How can I help you today?"),
        (SYS_CHAT_EN, "Thank you!", "You're welcome! Let me know if you need anything else."),
        (SYS_CHAT_EN, "Explain Big-O notation in one sentence.", "Big-O notation describes how an algorithm's runtime or memory usage scales as input size grows."),
        (SYS_CHAT_EN, "What is a mutex?", "A mutex is a mutual exclusion lock that ensures only one thread accesses a shared resource at a time."),
    ]
    for q1, a1, q2, a2 in tr_qas:
        single_chat_tr.append((SYS_CHAT_JA, q1, a1))
        single_chat_tr.append((SYS_CHAT_JA, f"簡単に教えて：{q1}", a1))
        single_chat_tr.append((SYS_CHAT_JA, q2, a2))

    single_chat_va = [(SYS_CHAT_JA, u, a) for u, a in greetings_va]
    for q1, a1, _, _ in va_qas:
        single_chat_va.append((SYS_CHAT_JA, q1, a1))

    # Fill to exact counts with JSON extraction & concise math/list ops
    seen_s = {norm_key(x[1]) for x in single_chat_tr} | {norm_key(x[1]) for x in single_chat_va}
    for sp_list, need_n, is_val in ((single_chat_tr, 240, False), (single_chat_va, 24, True)):
        while len(sp_list) < need_n:
            u, a = make_mini_task(rng, is_val)
            u = u.replace("話が変わりますが、", "").replace("別の質問です。", "").replace("ついでに", "").replace("話題を変えますが、", "")
            if norm_key(u) not in seen_s:
                seen_s.add(norm_key(u))
                sp_list.append((SYS_CHAT_JA, u, a))

    for sys_p, u, a in single_chat_tr[:240]:
        train_items.append({"category": "chat_mt", "sub": "single_chat", "messages": [{"role": "system", "content": sys_p}, {"role": "user", "content": u}, {"role": "assistant", "content": a}]})
    for sys_p, u, a in single_chat_va[:24]:
        val_items.append({"category": "chat_mt", "sub": "single_chat", "messages": [{"role": "system", "content": sys_p}, {"role": "user", "content": u}, {"role": "assistant", "content": a}]})

    # 1C. Local-Document Grounded RAG (300-950 tokens, exercises 2048 ctx!) (Train 160 / Val 16)
    project_names = [
        "AuroraGW", "VortexDB", "KestrelFS", "NimbusAuth", "PulseMQ", "HeliosCache",
        "OrionSync", "ZephyrProxy", "CobaltKV", "TundraLog", "PrismSearch", "NovaBatch",
        "AtlasBuild", "QuartzMail", "MirageCDN", "BorealRPC", "DeltaStore", "ApexRunner",
    ]
    val_projects = {"MirageCDN", "BorealRPC", "DeltaStore", "ApexRunner"}
    regions = ["ap-northeast-1", "us-west-2", "eu-central-1", "ap-southeast-1"]
    auth_modes = ["Ed25519 JWT", "mTLS + OAuth2", "API Key (HMAC-SHA256)", "OIDC PKCE"]
    storages = ["NVMe RAID-10", "SQLite WAL", "PostgreSQL 16", "RocksDB LSM"]
    owners = ["開発基盤チーム", "SREグループ", "プラットフォーム課", "セキュリティチーム"]

    def make_rag_doc(pname: str, r: random.Random) -> tuple[str, dict[str, str]]:
        port = str(r.choice([8080, 8443, 9000, 9090, 7070, 6379, 5432, 1236]))
        timeout = f"{r.choice([15, 30, 45, 60, 120])}秒"
        max_conn = f"{r.choice([256, 512, 1024, 2048, 4096])}接続"
        retention = f"{r.choice([14, 30, 90, 180, 365])}日"
        reg = r.choice(regions)
        auth = r.choice(auth_modes)
        stor = r.choice(storages)
        own = r.choice(owners)
        ver = f"v{r.randint(1,4)}.{r.randint(0,9)}.{r.randint(0,5)}"
        doc = (
            f"<local_document title=\"{pname} 運用・技術仕様書 ({ver})\">\n"
            f"1. 概要\n"
            f"{pname} はローカルおよびオンプレミス環境向けに設計された高信頼サービスコンポーネントです。"
            f"管理担当は {own} であり、本番クラスタはリージョン {reg} に配置されています。"
            f"すべての設定変更は Git 管理下の宣言的マニフェストを通して適用され、ローリング更新によって無停止デプロイを維持します。\n\n"
            f"2. ネットワークと接続上限\n"
            f"待受ポートは TCP {port} を標準とし、内部ヘルスチェックは `/healthz` エンドポイントで 5 秒間隔に実行されます。"
            f"クライアント1リクエストあたりのタイムアウト上限は {timeout} です。"
            f"単一ノードの最大同時接続数は {max_conn} に制限されており、超過時は HTTP 429 を返却してバックプレッシャーを働かせます。\n\n"
            f"3. 認証・データ永続化・ログ保持\n"
            f"API 認証方式には {auth} を採用しています。トークン失効リストはインメモリキャッシュで同期されます。"
            f"永続ストレージエンジンは {stor} を使用し、日次スナップショットを午前 3:00 に取得します。"
            f"監査ログおよびアクセスログの保持期間は {retention} で、期限超過分は自動圧縮のうえ削除されます。\n\n"
            f"4. 障害対応メモ\n"
            f"CPU 使用率が 85% を 5 分連続で超えた場合はアラートが発報されます。ディスク空き容量が 15% 未満になった場合は"
            f"直ちに旧ログのローテーションを手動実行し、リードレプリカへのトラフィック退避を行ってください。\n"
            f"</local_document>"
        )
        facts = {
            "port": port, "timeout": timeout, "max_conn": max_conn,
            "retention": retention, "auth": auth, "storage": stor, "owner": own, "ver": ver,
        }
        return doc, facts

    rag_q_specs = [
        ("port", "{p}の標準待受ポート番号はいくつですか？", "{p}の標準待受ポートは TCP {val} です。"),
        ("timeout", "{p}のリクエストタイムアウト上限を教えてください。", "{p}のリクエストタイムアウト上限は {val} です。"),
        ("max_conn", "{p}の単一ノード最大同時接続数は？", "{p}の単一ノード最大同時接続数は {val} です。"),
        ("retention", "{p}の監査ログ保持期間は何日ですか？", "{p}の監査ログ保持期間は {val} です。"),
        ("auth", "{p}で採用されているAPI認証方式は何ですか？", "{p}のAPI認証方式は {val} です。"),
        ("storage", "{p}の永続ストレージエンジンは何ですか？", "{p}の永続ストレージエンジンは {val} です。"),
        ("missing", "{p}の年間ライセンス料金はいくらですか？", "提供された文書には年間ライセンス料金についての記載がありません。"),
        ("missing2", "{p}の開発責任者の個人メールアドレスを教えてください。", "提供された文書には個人メールアドレスについての記載がありません。"),
    ]

    for split_is_val, target_cnt in ((False, 160), (True, 16)):
        dest = val_items if split_is_val else train_items
        p_pool = [p for p in project_names if (p in val_projects) == split_is_val]
        for idx in range(target_cnt):
            pn = p_pool[idx % len(p_pool)]
            doc, facts = make_rag_doc(pn, rng)
            key, q_tmpl, a_tmpl = rag_q_specs[idx % len(rag_q_specs)]
            q = f"{doc}\n\n質問: {q_tmpl.format(p=pn)}"
            ans = a_tmpl.format(p=pn, val=facts.get(key, ""))
            # Half of RAG examples are 2-turn grounded follow-ups!
            if idx % 2 == 0:
                k2, q2_tmpl, a2_tmpl = rag_q_specs[(idx + 3) % len(rag_q_specs)]
                msgs = [
                    {"role": "system", "content": SYS_RAG},
                    {"role": "user", "content": q},
                    {"role": "assistant", "content": ans},
                    {"role": "user", "content": q2_tmpl.format(p=pn)},
                    {"role": "assistant", "content": a2_tmpl.format(p=pn, val=facts.get(k2, ""))},
                ]
            else:
                msgs = [
                    {"role": "system", "content": SYS_RAG},
                    {"role": "user", "content": q},
                    {"role": "assistant", "content": ans},
                ]
            dest.append({"category": "rag", "sub": "local_doc_rag", "messages": msgs})

    return train_items, val_items


# =============================================================================
# 2. Contrastive Code Strengthening (Rust/Python/TS/C++: Train 1,000 / Val 130 + Val8)
# =============================================================================
def build_contrastive_code(rng: random.Random) -> tuple[list[dict[str, Any]], list[dict[str, Any]], list[dict[str, Any]]]:
    # Independent 8-question held-out Contrastive Code Eval (strictly disjoint function names/prompts from Train)
    code_contrast_val_8: list[dict[str, Any]] = [
        {
            "id": "rust_sum_slice",
            "lang": "rust",
            "system": SYS_CODE,
            "user": "Rustでスライス&[i32]の合計値を返す関数sum_sliceを書いてください。",
            "must_contain_any": [".sum()", "+= x", "+= *x", "+= n"],
            "must_not_contain": ["x * x", "* x", "pow("],
            "reference": "```rust\npub fn sum_slice(nums: &[i32]) -> i32 {\n    nums.iter().copied().sum()\n}\n```",
        },
        {
            "id": "rust_filter_odd",
            "lang": "rust",
            "system": SYS_CODE,
            "user": "Rustでスライス&[i32]から奇数だけを抽出したVec<i32>を返す関数extract_oddsを書いてください。",
            "must_contain_any": ["% 2 != 0", "% 2 == 1", "& 1 == 1", "& 1 != 0"],
            "must_not_contain": ["% 2 == 0", "> 0", ">= 0"],
            "reference": "```rust\npub fn extract_odds(nums: &[i32]) -> Vec<i32> {\n    nums.iter().copied().filter(|&x| x % 2 != 0).collect()\n}\n```",
        },
        {
            "id": "py_sum_squares",
            "lang": "python",
            "system": SYS_CODE,
            "user": "Pythonで整数リストの各要素を2乗した合計を返す関数total_squaresを書いてください。",
            "must_contain_any": ["x * x", "x ** 2", "x**2", "n * n", "n ** 2", "n**2"],
            "must_not_contain": ["return sum(nums)"],
            "reference": "```python\ndef total_squares(nums: list[int]) -> int:\n    return sum(x * x for x in nums)\n```",
        },
        {
            "id": "py_filter_negative",
            "lang": "python",
            "system": SYS_CODE,
            "user": "Pythonで整数リストから負の数（0未満）のみを抽出する関数pick_negativesを書いてください。",
            "must_contain_any": ["< 0"],
            "must_not_contain": ["> 0", ">= 0", "% 2"],
            "reference": "```python\ndef pick_negatives(nums: list[int]) -> list[int]:\n    return [x for x in nums if x < 0]\n```",
        },
        {
            "id": "ts_filter_even",
            "lang": "ts",
            "system": SYS_CODE,
            "user": "TypeScriptで数値配列から偶数だけ返す関数filterEvenを書いてください。",
            "must_contain_any": ["% 2 === 0", "% 2 == 0"],
            "must_not_contain": [">= 0", "> 0", "!== 0"],
            "reference": "```ts\nexport function filterEven(nums: number[]): number[] {\n  return nums.filter((n) => n % 2 === 0);\n}\n```",
        },
        {
            "id": "ts_min_or_null",
            "lang": "ts",
            "system": SYS_CODE,
            "user": "TypeScriptで数値配列の最小値（空配列ならnull）を返す関数findMinOrNullを書いてください。",
            "must_contain_any": ["Math.min"],
            "must_not_contain": ["Math.max"],
            "reference": "```ts\nexport function findMinOrNull(nums: number[]): number | null {\n  return nums.length === 0 ? null : Math.min(...nums);\n}\n```",
        },
        {
            "id": "cpp_sum_vec",
            "lang": "cpp",
            "system": SYS_CODE,
            "user": "C++でconst std::vector<int>&の合計値を返す関数calc_sumを書いてください。",
            "must_contain_any": ["+=", "std::accumulate"],
            "must_not_contain": ["* x", "* v"],
            "reference": "```cpp\n#include <vector>\n\nint calc_sum(const std::vector<int>& nums) {\n    int total = 0;\n    for (int x : nums) {\n        total += x;\n    }\n    return total;\n}\n```",
        },
        {
            "id": "cpp_count_even",
            "lang": "cpp",
            "system": SYS_CODE,
            "user": "C++でconst std::vector<int>&に含まれる偶数の個数を返す関数num_evensを書いてください。",
            "must_contain_any": ["% 2 == 0"],
            "must_not_contain": ["% 2 != 0", "> 0", ">= 0"],
            "reference": "```cpp\n#include <vector>\n\nint num_evens(const std::vector<int>& nums) {\n    int count = 0;\n    for (int x : nums) {\n        if (x % 2 == 0) {\n            ++count;\n        }\n    }\n    return count;\n}\n```",
        },
    ]
    forbidden_fn_names = {
        "sum_slice", "extract_odds", "total_squares", "pick_negatives",
        "filterEven", "findMinOrNull", "calc_sum", "num_evens",
    }
    forbidden_prompts = {norm_key(x["user"]) for x in code_contrast_val_8}

    train_items: list[dict[str, Any]] = []
    val_items: list[dict[str, Any]] = []

    # Contrastive operator families across all 4 languages (many distinct function names so model learns
    # semantic mapping from description -> exact operator, NOT memorizing one fixed function name!)
    agg_families = [
        ("sum_all", "合計値（単純な総和）", ["sum_vals", "total_all", "add_all", "sum_items", "sum_nums", "get_total"]),
        ("sum_sq", "各要素を2乗した合計（2乗和）", ["sum_squares", "sq_total", "sum_sq_vals", "sum_of_squares", "quad_sum"]),
        ("sum_abs", "各要素の絶対値の合計", ["sum_abs", "abs_total", "total_abs", "sum_abs_vals"]),
        ("prod_all", "全要素の積", ["prod_all", "mul_all", "product_vals", "calc_product"]),
        ("min_opt", "最小値（空ならNone/null）", ["min_val", "get_min", "smallest_val", "min_item"]),
        ("max_opt", "最大値（空ならNone/null）", ["max_val", "get_max", "largest_val", "max_item"]),
    ]

    filter_families = [
        ("even", "偶数のみ（2で割り切れる数）", ["get_evens", "keep_evens", "select_even", "even_only", "evens_of", "only_even"]),
        ("odd", "奇数のみ（2で割り切れない数）", ["get_odds", "keep_odds", "select_odd", "odd_only", "odds_of", "only_odd"]),
        ("pos", "正の数のみ（0より大きい数）", ["get_positives", "keep_positive", "select_pos", "pos_only", "only_positive"]),
        ("nonneg", "0以上の数のみ（非負の数）", ["get_non_neg", "keep_non_neg", "select_ge_zero", "non_negative_only"]),
        ("neg", "負の数のみ（0未満の数）", ["get_negatives", "keep_negative", "select_neg", "neg_only", "only_negative"]),
        ("nonzero", "0以外の数のみ", ["get_non_zero", "skip_zeros", "non_zero_only", "nonzero_items"]),
    ]

    count_families = [
        ("even", "偶数の個数", ["count_evens", "cnt_even", "how_many_even", "tally_even"]),
        ("odd", "奇数の個数", ["count_odds", "cnt_odd", "how_many_odd", "tally_odd"]),
        ("pos", "正の数（0より大きい数）の個数", ["count_pos", "cnt_positive", "how_many_pos"]),
        ("neg", "負の数（0未満の数）の個数", ["count_neg", "cnt_negative", "how_many_neg"]),
        ("zero", "0の個数", ["count_zeros", "cnt_zero", "how_many_zero"]),
    ]

    def code_agg(lang: str, kind: str, fn: str) -> str:
        if lang == "rust":
            bodies = {
                "sum_all": ("i32", "nums.iter().copied().sum()"),
                "sum_sq": ("i32", "nums.iter().map(|&x| x * x).sum()"),
                "sum_abs": ("i32", "nums.iter().map(|&x| x.abs()).sum()"),
                "prod_all": ("i64", "nums.iter().map(|&x| x as i64).product()"),
                "min_opt": ("Option<i32>", "nums.iter().copied().min()"),
                "max_opt": ("Option<i32>", "nums.iter().copied().max()"),
            }
            ret, b = bodies[kind]
            return f"```rust\npub fn {fn}(nums: &[i32]) -> {ret} {{\n    {b}\n}}\n```"
        if lang == "python":
            bodies = {
                "sum_all": ("int", "return sum(nums)"),
                "sum_sq": ("int", "return sum(x * x for x in nums)"),
                "sum_abs": ("int", "return sum(abs(x) for x in nums)"),
                "prod_all": ("int", "res = 1\n    for x in nums:\n        res *= x\n    return res"),
                "min_opt": ("int | None", "return min(nums) if nums else None"),
                "max_opt": ("int | None", "return max(nums) if nums else None"),
            }
            ret, b = bodies[kind]
            return f"```python\ndef {fn}(nums: list[int]) -> {ret}:\n    {b}\n```"
        if lang == "ts":
            bodies = {
                "sum_all": ("number", "return nums.reduce((acc, x) => acc + x, 0);"),
                "sum_sq": ("number", "return nums.reduce((acc, x) => acc + x * x, 0);"),
                "sum_abs": ("number", "return nums.reduce((acc, x) => acc + Math.abs(x), 0);"),
                "prod_all": ("number", "return nums.reduce((acc, x) => acc * x, 1);"),
                "min_opt": ("number | null", "return nums.length === 0 ? null : Math.min(...nums);"),
                "max_opt": ("number | null", "return nums.length === 0 ? null : Math.max(...nums);"),
            }
            ret, b = bodies[kind]
            return f"```ts\nexport function {fn}(nums: number[]): {ret} {{\n  {b}\n}}\n```"
        # cpp
        bodies = {
            "sum_all": ("int", "int total = 0;\n    for (int x : nums) total += x;\n    return total;"),
            "sum_sq": ("int", "int total = 0;\n    for (int x : nums) total += x * x;\n    return total;"),
            "sum_abs": ("int", "int total = 0;\n    for (int x : nums) total += (x < 0 ? -x : x);\n    return total;"),
            "prod_all": ("long long", "long long prod = 1;\n    for (int x : nums) prod *= x;\n    return prod;"),
            "min_opt": ("std::optional<int>", "if (nums.empty()) return std::nullopt;\n    int best = nums[0];\n    for (int x : nums) if (x < best) best = x;\n    return best;"),
            "max_opt": ("std::optional<int>", "if (nums.empty()) return std::nullopt;\n    int best = nums[0];\n    for (int x : nums) if (x > best) best = x;\n    return best;"),
        }
        ret, b = bodies[kind]
        inc = "#include <optional>\n#include <vector>" if "optional" in ret else "#include <vector>"
        return f"```cpp\n{inc}\n\n{ret} {fn}(const std::vector<int>& nums) {{\n    {b}\n}}\n```"

    def code_filter(lang: str, kind: str, fn: str) -> str:
        conds = {
            "even": ("x % 2 == 0", "x % 2 === 0"),
            "odd": ("x % 2 != 0", "x % 2 !== 0"),
            "pos": ("x > 0", "x > 0"),
            "nonneg": ("x >= 0", "x >= 0"),
            "neg": ("x < 0", "x < 0"),
            "nonzero": ("x != 0", "x !== 0"),
        }
        c_std, c_ts = conds[kind]
        if lang == "rust":
            return f"```rust\npub fn {fn}(nums: &[i32]) -> Vec<i32> {{\n    nums.iter().copied().filter(|&x| {c_std}).collect()\n}}\n```"
        if lang == "python":
            return f"```python\ndef {fn}(nums: list[int]) -> list[int]:\n    return [x for x in nums if {c_std}]\n```"
        if lang == "ts":
            return f"```ts\nexport function {fn}(nums: number[]): number[] {{\n  return nums.filter((x) => {c_ts});\n}}\n```"
        return f"```cpp\n#include <vector>\n\nstd::vector<int> {fn}(const std::vector<int>& nums) {{\n    std::vector<int> out;\n    for (int x : nums) {{\n        if ({c_std}) out.push_back(x);\n    }}\n    return out;\n}}\n```"

    def code_count(lang: str, kind: str, fn: str) -> str:
        conds = {
            "even": ("x % 2 == 0", "x % 2 === 0"),
            "odd": ("x % 2 != 0", "x % 2 !== 0"),
            "pos": ("x > 0", "x > 0"),
            "neg": ("x < 0", "x < 0"),
            "zero": ("x == 0", "x === 0"),
        }
        c_std, c_ts = conds[kind]
        if lang == "rust":
            return f"```rust\npub fn {fn}(nums: &[i32]) -> usize {{\n    nums.iter().filter(|&&x| {c_std}).count()\n}}\n```"
        if lang == "python":
            return f"```python\ndef {fn}(nums: list[int]) -> int:\n    return sum(1 for x in nums if {c_std})\n```"
        if lang == "ts":
            return f"```ts\nexport function {fn}(nums: number[]): number {{\n  return nums.filter((x) => {c_ts}).length;\n}}\n```"
        return f"```cpp\n#include <vector>\n\nint {fn}(const std::vector<int>& nums) {{\n    int count = 0;\n    for (int x : nums) {{\n        if ({c_std}) ++count;\n    }}\n    return count;\n}}\n```"

    lang_labels = {"rust": "Rust", "python": "Python", "ts": "TypeScript", "cpp": "C++"}
    lang_inputs = {"rust": "スライス&[i32]", "python": "整数リスト", "ts": "数値配列", "cpp": "const std::vector<int>&"}

    seen_code = set(forbidden_prompts)

    # Generate all single-turn contrastive examples (hold out last function name per family for Val)
    for lang in ("rust", "python", "ts", "cpp"):
        L = lang_labels[lang]
        I = lang_inputs[lang]
        for fam, desc, fns in agg_families:
            for idx, fn in enumerate(fns):
                if fn in forbidden_fn_names:
                    continue
                is_val = (idx == len(fns) - 1)
                prompts = [
                    f"{L}で{I}の{desc}を返す関数{fn}を書いてください。",
                    f"{L}で{desc}を計算する関数`{fn}`を実装してください。",
                ]
                code = code_agg(lang, fam, fn)
                for p_i, u in enumerate(prompts):
                    if is_val and p_i > 0:
                        continue
                    if norm_key(u) not in seen_code:
                        seen_code.add(norm_key(u))
                        rec = {"category": "code", "sub": lang, "messages": [{"role": "system", "content": SYS_CODE}, {"role": "user", "content": u}, {"role": "assistant", "content": code}]}
                        (val_items if is_val else train_items).append(rec)

        for fam, desc, fns in filter_families:
            for idx, fn in enumerate(fns):
                if fn in forbidden_fn_names:
                    continue
                is_val = (idx == len(fns) - 1)
                prompts = [
                    f"{L}で{I}から{desc}を抽出する関数{fn}を書いてください。",
                    f"{L}で{desc}だけ残す関数`{fn}`を実装してください。",
                ]
                code = code_filter(lang, fam, fn)
                for p_i, u in enumerate(prompts):
                    if is_val and p_i > 0:
                        continue
                    if norm_key(u) not in seen_code:
                        seen_code.add(norm_key(u))
                        rec = {"category": "code", "sub": lang, "messages": [{"role": "system", "content": SYS_CODE}, {"role": "user", "content": u}, {"role": "assistant", "content": code}]}
                        (val_items if is_val else train_items).append(rec)

        for fam, desc, fns in count_families:
            for idx, fn in enumerate(fns):
                if fn in forbidden_fn_names:
                    continue
                is_val = (idx == len(fns) - 1)
                u = f"{L}で{I}に含まれる{desc}を返す関数{fn}を書いてください。"
                code = code_count(lang, fam, fn)
                if norm_key(u) not in seen_code:
                    seen_code.add(norm_key(u))
                    rec = {"category": "code", "sub": lang, "messages": [{"role": "system", "content": SYS_CODE}, {"role": "user", "content": u}, {"role": "assistant", "content": code}]}
                    (val_items if is_val else train_items).append(rec)

    # Multi-turn Contrastive Code Refinement (e.g. write even -> now change to odd; write sum -> now sum_squares!)
    # Directly teaches the model to pay sharp attention to operator distinctions!
    contrast_turns = [
        ("filter", "even", "odd", "条件を「奇数のみ」に変えた関数に書き換えてください。"),
        ("filter", "pos", "neg", "今度は「負の数のみ（0未満）」を抽出するように変えてください。"),
        ("filter", "even", "pos", "次は「正の数のみ（0より大きい数）」を抽出する版にしてください。"),
        ("filter", "nonneg", "even", "条件を「偶数のみ（2で割り切れる数）」に変更してください。"),
        ("agg", "sum_all", "sum_sq", "今度は単純合計ではなく「各要素の2乗和」に変えてください。"),
        ("agg", "sum_sq", "sum_all", "2乗せず単純な合計値（総和）を返す版に直してください。"),
        ("agg", "min_opt", "max_opt", "最小値ではなく最大値を返すように書き換えてください。"),
        ("agg", "max_opt", "min_opt", "最大値ではなく最小値を返すように変更してください。"),
        ("count", "even", "odd", "偶数ではなく奇数の個数を数える版に変えてください。"),
        ("count", "pos", "zero", "正の数ではなく0の個数を数えるように変更してください。"),
    ]
    for lang in ("rust", "python", "ts", "cpp"):
        L = lang_labels[lang]
        I = lang_inputs[lang]
        for idx, (cat_k, k1, k2, follow_u) in enumerate(contrast_turns):
            is_val = (idx >= 8)
            fn1 = f"op_{k1}_v1"
            fn2 = f"op_{k2}_v2"
            if cat_k == "filter":
                c1, c2 = code_filter(lang, k1, fn1), code_filter(lang, k2, fn2)
                d1 = dict((a, b) for a, b, _ in filter_families)[k1]
                u1 = f"{L}で{I}から{d1}を返す関数{fn1}を書いてください。"
            elif cat_k == "agg":
                c1, c2 = code_agg(lang, k1, fn1), code_agg(lang, k2, fn2)
                d1 = dict((a, b) for a, b, _ in agg_families)[k1]
                u1 = f"{L}で{I}の{d1}を返す関数{fn1}を書いてください。"
            else:
                c1, c2 = code_count(lang, k1, fn1), code_count(lang, k2, fn2)
                d1 = dict((a, b) for a, b, _ in count_families)[k1]
                u1 = f"{L}で{I}の{d1}を返す関数{fn1}を書いてください。"
            msgs = [
                {"role": "system", "content": SYS_CODE},
                {"role": "user", "content": u1},
                {"role": "assistant", "content": c1},
                {"role": "user", "content": f"関数名を`{fn2}`にして、{follow_u}"},
                {"role": "assistant", "content": c2},
            ]
            (val_items if is_val else train_items).append({"category": "code", "sub": f"{lang}_mt", "messages": msgs})

    # Core algorithms & bugfixes across Rust / Python / TS / C++
    core_algos = [
        ("rust", "Rustで文字列が回文か判定する関数is_palindromeを書いてください。",
         "```rust\npub fn is_palindrome(s: &str) -> bool {\n    let cs: Vec<char> = s.chars().collect();\n    cs.iter().eq(cs.iter().rev())\n}\n```"),
        ("rust", "Rustでソート済みスライスの二分探索binary_searchを書いてください。",
         "```rust\npub fn binary_search(arr: &[i32], target: i32) -> Option<usize> {\n    let (mut lo, mut hi) = (0, arr.len());\n    while lo < hi {\n        let mid = lo + (hi - lo) / 2;\n        match arr[mid].cmp(&target) {\n            std::cmp::Ordering::Equal => return Some(mid),\n            std::cmp::Ordering::Less => lo = mid + 1,\n            std::cmp::Ordering::Greater => hi = mid,\n        }\n    }\n    None\n}\n```"),
        ("rust", "Rustでゼロ除算を防ぐsafe_div(a: f64, b: f64)を書いてください。",
         "```rust\npub fn safe_div(a: f64, b: f64) -> Option<f64> {\n    if b == 0.0 { None } else { Some(a / b) }\n}\n```"),
        ("python", "Pythonで文字列が回文か判定する関数is_palindromeを書いてください。",
         "```python\ndef is_palindrome(s: str) -> bool:\n    return s == s[::-1]\n```"),
        ("python", "Pythonでフィボナッチ数のn番目を返す反復関数fibを書いてください。",
         "```python\ndef fib(n: int) -> int:\n    a, b = 0, 1\n    for _ in range(n):\n        a, b = b, a + b\n    return a\n```"),
        ("python", "Pythonで単語の出現回数を辞書で返す関数word_freqを書いてください。",
         "```python\ndef word_freq(text: str) -> dict[str, int]:\n    counts: dict[str, int] = {}\n    for w in text.split():\n        counts[w] = counts.get(w, 0) + 1\n    return counts\n```"),
        ("ts", "TypeScriptで安全にJSONをパースするsafeParseJsonを書いてください。",
         "```ts\nexport function safeParseJson<T>(raw: string): T | null {\n  try {\n    return JSON.parse(raw) as T;\n  } catch {\n    return null;\n  }\n}\n```"),
        ("ts", "TypeScriptで配列の重複を取り除くジェネリック関数uniqueを書いてください。",
         "```ts\nexport function unique<T>(items: T[]): T[] {\n  return Array.from(new Set(items));\n}\n```"),
        ("cpp", "C++で文字列が回文か判定する関数is_palindromeを書いてください。",
         "```cpp\n#include <string>\n\nbool is_palindrome(const std::string& s) {\n    size_t l = 0, r = s.size();\n    while (l + 1 < r) {\n        if (s[l++] != s[--r]) return false;\n    }\n    return true;\n}\n```"),
        ("cpp", "C++でソート済みvectorの二分探索binary_searchを書いてください。",
         "```cpp\n#include <vector>\n\nint binary_search(const std::vector<int>& arr, int target) {\n    int lo = 0, hi = static_cast<int>(arr.size()) - 1;\n    while (lo <= hi) {\n        int mid = lo + (hi - lo) / 2;\n        if (arr[mid] == target) return mid;\n        if (arr[mid] < target) lo = mid + 1;\n        else hi = mid - 1;\n    }\n    return -1;\n}\n```"),
        ("cpp", "C++で0除算を防ぐ関数safe_divをstd::optional<double>で書いてください。",
         "```cpp\n#include <optional>\n\nstd::optional<double> safe_div(double a, double b) {\n    if (b == 0.0) return std::nullopt;\n    return a / b;\n}\n```"),
        ("cpp", "C++で素数判定関数is_prime(long long n)を書いてください。",
         "```cpp\nbool is_prime(long long n) {\n    if (n < 2) return false;\n    for (long long d = 2; d * d <= n; ++d) {\n        if (n % d == 0) return false;\n    }\n    return true;\n}\n```"),
    ]
    for lang, u, a in core_algos:
        if norm_key(u) not in seen_code:
            seen_code.add(norm_key(u))
            train_items.append({"category": "code", "sub": lang, "messages": [{"role": "system", "content": SYS_CODE}, {"role": "user", "content": u}, {"role": "assistant", "content": a}]})

    # Top up Train to 1,000 with threshold filters & bugfixes across all 4 languages
    thresholds = [5, 10, 15, 20, 50, 75, 100, 250]
    for lang in ("rust", "python", "ts", "cpp"):
        L = lang_labels[lang]
        I = lang_inputs[lang]
        for thr in thresholds:
            for op, ja_op, fn_tag in ((">", "より大きい", "gt"), (">=", "以上の", "ge"), ("<", "未満の", "lt"), ("<=", "以下の", "le")):
                fn = f"filter_{fn_tag}_{thr}"
                u = f"{L}で{I}から{thr}{ja_op}数値だけ抽出する関数{fn}を書いてください。"
                if lang == "rust":
                    a = f"```rust\npub fn {fn}(nums: &[i32]) -> Vec<i32> {{\n    nums.iter().copied().filter(|&x| x {op} {thr}).collect()\n}}\n```"
                elif lang == "python":
                    a = f"```python\ndef {fn}(nums: list[int]) -> list[int]:\n    return [x for x in nums if x {op} {thr}]\n```"
                elif lang == "ts":
                    a = f"```ts\nexport function {fn}(nums: number[]): number[] {{\n  return nums.filter((x) => x {op} {thr});\n}}\n```"
                else:
                    a = f"```cpp\n#include <vector>\n\nstd::vector<int> {fn}(const std::vector<int>& nums) {{\n    std::vector<int> out;\n    for (int x : nums) if (x {op} {thr}) out.push_back(x);\n    return out;\n}}\n```"
                if norm_key(u) not in seen_code:
                    seen_code.add(norm_key(u))
                    rec = {"category": "code", "sub": lang, "messages": [{"role": "system", "content": SYS_CODE}, {"role": "user", "content": u}, {"role": "assistant", "content": a}]}
                    (val_items if thr == 75 else train_items).append(rec)

    # Bugfixes (zero-division, empty-slice, mutable ref, missing await) for Train & Val
    bf_fns = [
        "calc_rate", "ratio_of", "avg_val", "norm_val", "hit_rate", "err_ratio",
        "load_avg", "fill_ratio", "speed_rate", "gain_val", "cpu_load", "mem_rate",
        "win_ratio", "pass_rate", "io_ratio", "unit_cost", "budget_div", "score_div",
    ]
    for idx, fn in enumerate(bf_fns):
        is_val = (idx >= 15)
        specs = [
            ("rust", f"Rustでゼロ除算を防ぐように修正してください：\n```rust\nfn {fn}(a: f64, b: f64) -> f64 {{ a / b }}\n```",
             f"分母が0の場合に `None` を返します。\n```rust\nfn {fn}(a: f64, b: f64) -> Option<f64> {{\n    if b == 0.0 {{ None }} else {{ Some(a / b) }}\n}}\n```"),
            ("python", f"Pythonでゼロ除算を防ぐように修正してください：\n```python\ndef {fn}(a: float, b: float) -> float:\n    return a / b\n```",
             f"ゼロ除算ガードを追加します。\n```python\ndef {fn}(a: float, b: float) -> float | None:\n    return None if b == 0 else a / b\n```"),
            ("ts", f"TypeScriptでゼロ除算を安全に扱うよう修正してください：\n```ts\nfunction {fn}(a: number, b: number): number {{ return a / b; }}\n```",
             f"`b === 0` のときに `null` を返します。\n```ts\nfunction {fn}(a: number, b: number): number | null {{\n  return b === 0 ? null : a / b;\n}}\n```"),
            ("cpp", f"C++でゼロ除算を防ぐように修正してください：\n```cpp\ndouble {fn}(double a, double b) {{ return a / b; }}\n```",
             f"`std::optional<double>` でゼロ除算を回避します。\n```cpp\n#include <optional>\ndouble_or_none: std::optional<double> {fn}(double a, double b) {{\n    if (b == 0.0) return std::nullopt;\n    return a / b;\n}}\n```".replace("double_or_none: ", "")),
        ]
        for lang, u, a in specs:
            if norm_key(u) not in seen_code:
                seen_code.add(norm_key(u))
                rec = {"category": "code", "sub": lang, "messages": [{"role": "system", "content": SYS_CODE}, {"role": "user", "content": u}, {"role": "assistant", "content": a}]}
                (val_items if is_val else train_items).append(rec)

    # Additional Contrastive Map / Predicate / Scale / Struct tasks across Rust, Python, TS, C++ (+450 diverse items)
    map_specs = [
        ("double", "各要素を2倍した配列/ベクタ", "x * 2", "x * 2"),
        ("triple", "各要素を3倍した配列/ベクタ", "x * 3", "x * 3"),
        ("square", "各要素を2乗した配列/ベクタ", "x * x", "x * x"),
        ("negate", "各要素の符号を反転した配列/ベクタ", "-x", "-x"),
        ("inc1", "各要素に1を加えた配列/ベクタ", "x + 1", "x + 1"),
        ("dec1", "各要素から1を引いた配列/ベクタ", "x - 1", "x - 1"),
        ("mod10", "各要素を10で割った余りの配列/ベクタ", "x % 10", "x % 10"),
        ("add10", "各要素に10を加えた配列/ベクタ", "x + 10", "x + 10"),
    ]
    map_fn_prefixes = ["map_", "apply_", "make_", "build_", "compute_", "transform_"]
    for lang in ("rust", "python", "ts", "cpp"):
        L = lang_labels[lang]
        I = lang_inputs[lang]
        for mk, mdesc, expr_std, expr_ts in map_specs:
            for pf in map_fn_prefixes:
                fn = f"{pf}{mk}"
                u = f"{L}で{I}の{mdesc}を返す関数{fn}を書いてください。"
                if lang == "rust":
                    a = f"```rust\npub fn {fn}(nums: &[i32]) -> Vec<i32> {{\n    nums.iter().map(|&x| {expr_std}).collect()\n}}\n```"
                elif lang == "python":
                    a = f"```python\ndef {fn}(nums: list[int]) -> list[int]:\n    return [{expr_std} for x in nums]\n```"
                elif lang == "ts":
                    a = f"```ts\nexport function {fn}(nums: number[]): number[] {{\n  return nums.map((x) => {expr_ts});\n}}\n```"
                else:
                    a = f"```cpp\n#include <vector>\n\nstd::vector<int> {fn}(const std::vector<int>& nums) {{\n    std::vector<int> out;\n    out.reserve(nums.size());\n    for (int x : nums) out.push_back({expr_std});\n    return out;\n}}\n```"
                if norm_key(u) not in seen_code:
                    seen_code.add(norm_key(u))
                    rec = {"category": "code", "sub": lang, "messages": [{"role": "system", "content": SYS_CODE}, {"role": "user", "content": u}, {"role": "assistant", "content": a}]}
                    (val_items if pf == "transform_" else train_items).append(rec)

    pred_specs = [
        ("all_pos", "全要素が正の数（> 0）か判定する", True, "x > 0", "x > 0"),
        ("all_nonneg", "全要素が0以上（>= 0）か判定する", True, "x >= 0", "x >= 0"),
        ("all_even", "全要素が偶数か判定する", True, "x % 2 == 0", "x % 2 === 0"),
        ("all_odd", "全要素が奇数か判定する", True, "x % 2 != 0", "x % 2 !== 0"),
        ("any_neg", "負の数（< 0）が1つでも含まれるか判定する", False, "x < 0", "x < 0"),
        ("any_zero", "0が1つでも含まれるか判定する", False, "x == 0", "x === 0"),
        ("any_even", "偶数が1つでも含まれるか判定する", False, "x % 2 == 0", "x % 2 === 0"),
        ("any_odd", "奇数が1つでも含まれるか判定する", False, "x % 2 != 0", "x % 2 !== 0"),
    ]
    for lang in ("rust", "python", "ts", "cpp"):
        L = lang_labels[lang]
        I = lang_inputs[lang]
        for pk, pdesc, is_all, c_std, c_ts in pred_specs:
            for pf in ("check_", "is_", "has_"):
                fn = f"{pf}{pk}"
                u = f"{L}で{I}について{pdesc}関数{fn}を書いてください。"
                if lang == "rust":
                    mth = "all" if is_all else "any"
                    a = f"```rust\npub fn {fn}(nums: &[i32]) -> bool {{\n    nums.iter().{mth}(|&x| {c_std})\n}}\n```"
                elif lang == "python":
                    mth = "all" if is_all else "any"
                    a = f"```python\ndef {fn}(nums: list[int]) -> bool:\n    return {mth}({c_std} for x in nums)\n```"
                elif lang == "ts":
                    mth = "every" if is_all else "some"
                    a = f"```ts\nexport function {fn}(nums: number[]): boolean {{\n  return nums.{mth}((x) => {c_ts});\n}}\n```"
                else:
                    if is_all:
                        a = f"```cpp\n#include <vector>\n\nbool {fn}(const std::vector<int>& nums) {{\n    for (int x : nums) if (!({c_std})) return false;\n    return true;\n}}\n```"
                    else:
                        a = f"```cpp\n#include <vector>\n\nbool {fn}(const std::vector<int>& nums) {{\n    for (int x : nums) if ({c_std}) return true;\n    return false;\n}}\n```"
                if norm_key(u) not in seen_code:
                    seen_code.add(norm_key(u))
                    rec = {"category": "code", "sub": lang, "messages": [{"role": "system", "content": SYS_CODE}, {"role": "user", "content": u}, {"role": "assistant", "content": a}]}
                    (val_items if pf == "has_" else train_items).append(rec)

    # Additional 2-turn multi-turn contrastive code dialogues (distinct names so model generalizes turn-2 edits)
    mt_extra_names = [("calc_a", "calc_b"), ("proc_1", "proc_2"), ("fn_first", "fn_second"), ("run_v1", "run_v2")]
    for lang in ("rust", "python", "ts", "cpp"):
        L = lang_labels[lang]
        I = lang_inputs[lang]
        for pair_i, (n1, n2) in enumerate(mt_extra_names):
            for cat_k, k1, k2, follow_u in contrast_turns:
                fn1 = f"{n1}_{k1}"
                fn2 = f"{n2}_{k2}"
                if cat_k == "filter":
                    c1, c2 = code_filter(lang, k1, fn1), code_filter(lang, k2, fn2)
                    d1 = dict((a, b) for a, b, _ in filter_families)[k1]
                    u1 = f"{L}で{I}から{d1}を抽出する関数{fn1}を書いてください。"
                elif cat_k == "agg":
                    c1, c2 = code_agg(lang, k1, fn1), code_agg(lang, k2, fn2)
                    d1 = dict((a, b) for a, b, _ in agg_families)[k1]
                    u1 = f"{L}で{I}の{d1}を計算する関数{fn1}を書いてください。"
                else:
                    c1, c2 = code_count(lang, k1, fn1), code_count(lang, k2, fn2)
                    d1 = dict((a, b) for a, b, _ in count_families)[k1]
                    u1 = f"{L}で{I}の{d1}を数える関数{fn1}を書いてください。"
                msgs = [
                    {"role": "system", "content": SYS_CODE},
                    {"role": "user", "content": u1},
                    {"role": "assistant", "content": c1},
                    {"role": "user", "content": f"関数名を`{fn2}`にして、{follow_u}"},
                    {"role": "assistant", "content": c2},
                ]
                train_items.append({"category": "code", "sub": f"{lang}_mt", "messages": msgs})

    rng.shuffle(train_items)
    rng.shuffle(val_items)
    assert len(train_items) >= 1000, f"code train only {len(train_items)}"
    assert len(val_items) >= 130, f"code val only {len(val_items)}"
    return train_items[:1000], val_items[:130], code_contrast_val_8


# =============================================================================
# 3. 4-Class Intent Router Strengthening (Train 1,200 / Val = v1 router_val_60)
# =============================================================================
def build_router_v2(rng: random.Random, v1_val_60: list[dict[str, Any]]) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    val_users_raw = [x["user"] for x in v1_val_60]
    val_norm_set = {norm_key(u) for u in val_users_raw}

    def is_leaky(prompt: str) -> bool:
        nk = norm_key(prompt)
        if nk in val_norm_set:
            return True
        for vu in val_users_raw:
            if jaccard_sim(prompt, vu) >= 0.72:
                return True
        return False

    pools: dict[str, list[str]] = {"chat": [], "code": [], "rag": [], "agent": []}

    # --- Explicit Contrastive Boundary Pairs (resolving v1's rag<->agent & agent<->chat/code errors!) ---
    # 1) Same noun: local doc lookup (RAG) vs action/shell/web/edit (AGENT) vs syntax/coding (CODE) vs general Q (CHAT)
    contrast_sets = [
        # Logs / Notes / Wiki / Manual / PDF / Config / Git / Tests / Weather / API / DB / Issues
        ("rag", "過去の障害記録ログからメモリリークが発生した原因の記述を探して。"),
        ("rag", "アーカイブ済みの定例議事録から設計方針が決まった背景を抜き出して。"),
        ("rag", "手元のObsidianノートにメモしてある自宅ルーターの設定値を確認して。"),
        ("rag", "保存しているObsidianの学習メモから推奨バッチサイズを調べて。"),
        ("rag", "ナレッジベースの運用手順書でデータベース復旧ステップを参照して。"),
        ("rag", "社内マニュアルPDFで障害発生時のエスカレーション手順を確認して。"),
        ("rag", "登録済みの仕様ドキュメントからアップロード容量の上限値を見つけて。"),
        ("rag", "ローカルのドキュメントフォルダ内にある利用規約から禁止事項を引用して。"),
        ("rag", "添付のPDFレポートに記載された昨年の利用者数推移を抜き出して。"),
        ("rag", "過去の設計メモからデータベース移行を延期した経緯の記述を探して。"),
        ("rag", "社内Wikiの保存ページから新入社員向けプロキシ設定の案内を探して。"),
        ("rag", "読み込んだREADMEファイルに書かれている起動オプション一覧を教えて。"),
        ("rag", "手元の論文PDFの関連研究セクションに挙げられているベースライン手法を調べて。"),
        ("rag", "保存済みの契約書ドキュメントに秘密保持期間が何年と書かれているか確認して。"),
        ("rag", "ナレッジベースのトラブルシューティング集で502エラー時の確認手順を参照して。"),
        ("rag", "Obsidianの過去ログからサーバー移行時に使ったドメイン設定を探して。"),
        ("rag", "アップロード済みの財務資料PDFから営業利益率の記述を引用して。"),
        ("rag", "登録されたセキュリティ基準書でAPIキーのローテーション周期を確認して。"),
        ("rag", "Look up the maximum retry count in our uploaded system spec PDF."),
        ("rag", "Search my saved Obsidian notes for the SSH port configuration."),
        ("rag", "Find the rollback procedure in the stored incident response manual."),
        ("rag", "Check the attached design doc for the supported database versions."),
        ("rag", "Quote the refund policy from the local customer handbook PDF."),
        ("rag", "Retrieve the benchmark baseline numbers from our archived project notes."),

        # AGENT (Git ops, Web fetch, test execution, file edits, process mgmt, schedule, CLI)
        ("agent", "新しいブランチfix/authを切って今の変更をすべてgit commitして。"),
        ("agent", "git checkout -b feature/cacheを実行して修正内容をコミットして。"),
        ("agent", "リポジトリでgit statusと直近10件のコミット履歴をコマンド確認して。"),
        ("agent", "現在の作業ツリーの変更をステージングしてリモートへpushして。"),
        ("agent", "今日の大阪の天気予報をWeb検索で取得して教えて。"),
        ("agent", "明日の横浜の降水確率をインターネットから調べてきて。"),
        ("agent", "最新のRust安定版リリース番号をWebで検索して確認して。"),
        ("agent", "現在のドル円為替レートをオンライン検索して取得して。"),
        ("agent", "ワークスペースでcargo testを実行して落ちているテストを報告して。"),
        ("agent", "Run pytest across the repository and report any failing tests."),
        ("agent", "Run cargo clippy and build the release binary in the workspace."),
        ("agent", "Execute npm run lint and fix any reported formatting errors."),
        ("agent", "Run go test ./... in the project directory and summarize failures."),
        ("agent", "settings.yamlのログレベルをinfoからdebugへ書き換えて保存して。"),
        ("agent", "作業ディレクトリにlogsフォルダを新規作成して古い出力を移動して。"),
        ("agent", "ポート8080を占有しているプロセスを特定して強制終了して。"),
        ("agent", "http://127.0.0.1:9000/statusへHTTPリクエストを送って応答コードを確認して。"),
        ("agent", "来週月曜の14時にコードレビューの予定をカレンダーへ追加して。"),
        ("agent", "cache/*.tmpファイルを全部削除してディスク残容量を確認して。"),
        ("agent", "GitHubの最新プルリクエストを5件CLIで取得して一覧にして。"),
        ("agent", "nvidia-smiをターミナルで叩いて現在のGPU温度とメモリ使用量を報告して。"),
        ("agent", "新しいPython仮想環境を作成してrequirements.txtをインストールして。"),
        ("agent", "Search the web for today's top technology headlines and summarize them."),
        ("agent", "Delete temporary build artifacts under dist/ and verify disk space."),

        # CODE (writing code/examples/queries/regex/bugfix — NOT executing tools!)
        ("code", "Pythonのpandasで欠損行を中央値で補完するサンプルコードを教えて。"),
        ("code", "Pythonのnumpyで配列のNaNを0に置換する実装例を書いて。"),
        ("code", "RustでVec<i32>を降順にソートするコード例を書いて。"),
        ("code", "TypeScriptでオブジェクト配列をキーでグループ化する関数を作って。"),
        ("code", "SQLで月別売上を集計するクエリが遅いのでインデックス案と改善SQLを出して。"),
        ("code", "ReactのuseMemoとuseCallbackの使い分けをコード例付きで説明して。"),
        ("code", "C++でstd::mapをループ中に安全に要素削除する書き方を教えて。"),
        ("code", "正規表現でIPv4アドレスに一致するパターンを作って。"),
        ("code", "Goでリトライ処理付きのHTTP POSTクライアント実装例を書いて。"),
        ("code", "Pythonのpytestでparametrizeを使ったテストコードの書き方を教えて。"),
        ("code", "JavaScriptのasync/awaitで並列実行とエラー捕捉をするコード例を書いて。"),
        ("code", "Dockerfileのレイヤーキャッシュを効かせる書き換え案を出して。"),
        ("code", "Rustの所有権移動エラーE0382を解消するリファクタリング例を教えて。"),
        ("code", "Write a Python decorator that logs function arguments and return values."),
        ("code", "BashワンライナーでCSVの2列目の合計を計算するawkコマンド例を書いて。"),
        ("code", "TypeScriptで判別共用体（Discriminated Union）を扱う型ガード関数を書いて。"),
        ("code", "Pythonでunittest.mockを使い外部API呼び出しをモック化するテスト例を書いて。"),
        ("code", "C++でスマートポインタunique_ptrの所有権移譲サンプルコードを見せて。"),
        ("code", "SQLのウィンドウ関数ROW_NUMBERでグループ内上位3件を取るクエリを書いて。"),
        ("code", "Regex pattern to validate ISO-8601 dates like 2026-11-27."),

        # CHAT (general Q&A, writing, paraphrasing, advice, brainstorming, casual conversation)
        ("chat", "こんにちは、今日も良い一日ですね。"),
        ("chat", "作業の集中力を保つためのシンプルな工夫を教えて。"),
        ("chat", "この文章をもう少し柔らかい表現に言い換えて：至急確認してください。"),
        ("chat", "「石の上にも三年」ということわざの意味をわかりやすく説明して。"),
        ("chat", "休日に家でまったり楽しめる趣味を3つ提案して。"),
        ("chat", "ミステリー小説の冒頭アイデアを2パターン考えてほしい。"),
        ("chat", "紅茶とコーヒーの香りの違いを簡単に教えて。"),
        ("chat", "Thanks for your help! Have a wonderful evening."),
        ("chat", "Explain the difference between mass and weight in two sentences."),
        ("chat", "最近観た映画の感想を整理したいので少し話を聞いて。"),
        ("chat", "スピーチの最初に聞き手を惹きつける挨拶フレーズを考えて。"),
        ("chat", "夏の熱中症対策として日常で手軽にできることは何ですか？"),
        ("chat", "気分が乗らない朝にスイッチを入れるコツを教えてほしい。"),
        ("chat", "読書を習慣化するためのおすすめの方法はありますか？"),
        ("chat", "友人への結婚祝いの短いメッセージ文例を2つ作って。"),
        ("chat", "英語で丁寧にお礼を伝えるフレーズを3つ教えて。"),
        ("chat", "眠気覚ましに効果的な簡単なストレッチを教えて。"),
        ("chat", "犬と猫それぞれの性格の傾向を簡潔に比べるとどう違う？"),
        ("chat", "新製品のキャッチコピー案を3つほどブレインストーミングして。"),
        ("chat", "丁寧なビジネスメールの結びの挨拶をいくつか教えて。"),
    ]
    for r_cls, txt in contrast_sets:
        pools[r_cls].append(txt)

    # Rich diverse procedural expansions per class (avoiding any overlap with router_val_60)
    # CHAT expansion
    chat_topics = [
        "早起き習慣", "タスク整理", "文章推敲", "英会話学習", "読書術", "健康管理",
        "デスク環境", "目標設計", "雑談のコツ", "論理思考", "日記の続け方", "写真入門",
        "散歩の効能", "料理の基本", "家計管理", "学習計画", "睡眠改善", "プレゼン構成",
        "チーム連携", "記憶定着", "時間配分", "アイデア出し", "ストレス軽減", "趣味選び",
        "旅行計画", "映画鑑賞", "音楽の選び方", "語彙力強化", "姿勢改善", "季節の挨拶",
        "贈り物選び", "自己分析", "面接の受け答え", "敬語の使い方", "要約のコツ", "質問力",
    ]
    chat_frames = [
        "{t}について初心者向けにわかりやすく説明して。",
        "{t}を無理なく続けるコツを3つ教えて。",
        "{t}に関するちょっとしたアイデアを提案して。",
        "{t}で気をつけるべきポイントを簡潔にまとめて。",
        "{t}をうまく進めるためのアドバイスをください。",
        "{t}のメリットとデメリットを2文で教えて。",
        "{t}について雑談ベースでおすすめを聞きたい。",
        "{t}を始めたいんだけど、最初の一歩はどうするといい？",
    ]
    for t in chat_topics:
        for fr in chat_frames:
            pools["chat"].append(fr.format(t=t))

    # CODE expansion
    code_langs = ["Rust", "Python", "TypeScript", "C++", "Go", "JavaScript", "SQL", "Bash"]
    code_tasks = [
        "配列から重複を除く実装例", "文字列反転関数", "JSONパースとエラー処理コード",
        "二分探索アルゴリズム", "ソートとフィルタのサンプル", "単体テストとモックの書き方",
        "非同期タイムアウト処理の例", "キャッシュ用ラッパー実装", "正規表現バリデーション例",
        "メモリリークを防ぐリファクタ例", "型安全パーサーの実装", "高速な頻度カウント処理",
        "スタックとキューの実装例", "日付フォーマット変換コード", "ログ集計ワンライナー例",
        "Null安全なハンドリング例", "並列処理ワーカーの書き方", "CSV読み込みスクリプト例",
        "リトライ付きHTTPリクエスト例", "インデックス活用クエリ改善案", "無限ループバグの修正案",
        "コンパイルエラーの解決例", "ジェネリックコンテナ実装", "ベンチマーク計測関数",
        "デコレータやクロージャの実装例", "設定構造体のデシリアライズ例",
    ]
    code_frames = [
        "{l}で{k}を書いてください。",
        "{l}を使った{k}を教えて。",
        "{l}における{k}の綺麗なコード例を見せて。",
    ]
    for l in code_langs:
        for k in code_tasks:
            pools["code"].append(rng.choice(code_frames).format(l=l, k=k))
            pools["code"].append(rng.choice(code_frames).format(l=l, k=k))

    # RAG expansion (local/uploaded/saved docs, PDFs, notes, wikis, manuals, logs)
    rag_srcs = [
        "アップロード済みの仕様書PDF", "社内ドキュメントベース", "保存済みの設計議事録",
        "ローカルのREADME文書", "ナレッジベースの運用マニュアル", "Obsidianの過去メモ",
        "添付の製品カタログPDF", "社内Wikiの保存ページ", "手元の契約書ファイル",
        "過去の実験ログメモ", "登録済みのセキュリティ規定", "添付の決算レポートPDF",
        "手元の学術論文PDF", "アーカイブされた会議記録", "保存済みの障害対応手順書",
        "プロジェクトの引き継ぎ資料", "ローカルのdocs配下ファイル", "社内FAQナレッジ",
    ]
    rag_targets = [
        "認証トークンの仕様", "同時接続数の上限値", "バックアップ保持期間", "障害時の復旧手順",
        "料金プランの条件", "必須環境変数の一覧", "バージョン互換性表", "SLA目標値",
        "承認ワークフロー", "暗号化アルゴリズム指定", "リリース延期の経緯", "実験データセット構成",
        "違約金・解約条項", "ネットワーク構成図のメモ", "オンボーディング手順", "評価スコアの根拠",
        "エラーコード一覧", "消費電力スペック", "ログ出力フォーマット規定", "保守サポート期限",
    ]
    rag_frames = [
        "{s}から{t}を検索して教えて。",
        "{s}に書かれている{t}を引用してください。",
        "{s}の中を確認して、{t}の記載を探して。",
        "{s}を参照して{t}を抜き出して。",
    ]
    for s in rag_srcs:
        for t in rag_targets:
            pools["rag"].append(rng.choice(rag_frames).format(s=s, t=t))

    # AGENT expansion (real actions: shell/CLI, git ops, file ops, web search, API calls, schedule)
    agent_specs = [
        ("テストスイート", ["をターミナルで実行して結果を報告して", "を実行して失敗箇所をまとめて", "をCLIから走らせて検証して"]),
        ("ビルドコマンド", ["を実行してエラーが出ないか確認して", "をワークスペースで走らせて成果物を作って"]),
        ("設定ファイル", ["のポート番号を書き換えて保存して", "のタイムアウト値を更新して保存して", "をバックアップフォルダへコピーして"]),
        ("Gitリポジトリ", ["で新ブランチを作成して変更をコミットして", "のgit statusと直近ログを実行して確認して", "の差分をステージングしてコミットして"]),
        ("最新の公式リリース情報", ["をWeb検索して調べてきて", "をオンラインから取得して教えて"]),
        ("今日の天気や最新ニュース", ["をWebから取得して要約して", "をインターネット検索して確認して"]),
        ("作業フォルダの不要ファイル", ["を削除してディスク空き容量を確認して", "を一覧取得して整理して"]),
        ("指定ポートのプロセス", ["をコマンドで調べて停止して", "を再起動して疎通確認して"]),
        ("ローカルAPIエンドポイント", ["へリクエストを送信してステータスを確認して", "のヘルスチェックをcurlで実行して"]),
        ("開発ミーティングの予定", ["をカレンダーへ新規登録して", "のリマインダーを明朝10時に設定して"]),
        ("GitHubのIssueやPR一覧", ["をCLIコマンドで取得して表示して", "の最新5件を取得してまとめて"]),
        ("依存パッケージの更新", ["コマンドを実行してバージョンを確認して", "をインストールして動作確認して"]),
        ("プロジェクトのリンター", ["を実行して警告を自動修正して", "を全ファイルに走らせて結果を報告して"]),
        ("システムのリソース使用率", ["をシェルコマンドで計測して報告して", "をnvidia-smiやpsで確認して"]),
        ("新規ディレクトリとメモファイル", ["を作成して初期テンプレートを書き込んで", "を生成して設定を保存して"]),
    ]
    agent_pre = ["", "今すぐ", "手元の環境で", "自動で", "シェルを使って", "ワークスペース内で", "ツールで", "確認のため", "そのまま", "続けて"]
    for obj, acts in agent_specs:
        for act in acts:
            for pre in agent_pre:
                pools["agent"].append(f"{pre}{obj}{act}。")

    # Filter out any duplicates or leaky prompts, sample 300 per class (= 1,200 Train)
    train_items: list[dict[str, Any]] = []
    max_sim_seen = 0.0
    for r_cls, raw_list in pools.items():
        seen_c: set[str] = set()
        clean: list[str] = []
        for p in raw_list:
            nk = norm_key(p)
            if nk in seen_c or is_leaky(p):
                continue
            seen_c.add(nk)
            clean.append(p)
        rng.shuffle(clean)
        assert len(clean) >= 300, f"router train {r_cls} only has {len(clean)}"
        ans = json.dumps({"route": r_cls}, separators=(",", ":"))
        for idx, p in enumerate(clean[:300]):
            # Compute worst-case similarity against val_60 for audit report
            for vu in val_users_raw:
                s = jaccard_sim(p, vu)
                if s > max_sim_seen:
                    max_sim_seen = s
            # 85% SYS_ROUTER_V2 (primary) + 15% SYS_ROUTER_V1 (backward compatibility)
            sys_p = SYS_ROUTER_V1 if (idx % 7 == 0) else SYS_ROUTER_V2
            train_items.append({
                "category": "router",
                "sub": r_cls,
                "messages": [
                    {"role": "system", "content": sys_p},
                    {"role": "user", "content": p},
                    {"role": "assistant", "content": ans},
                ],
            })

    # Val 60: reuse v1's exact held-out 60 prompts with SYS_ROUTER_V2
    val_items: list[dict[str, Any]] = []
    for rec in v1_val_60:
        val_items.append({
            "category": "router",
            "sub": rec["sub"],
            "messages": [
                {"role": "system", "content": SYS_ROUTER_V2},
                {"role": "user", "content": rec["user"]},
                {"role": "assistant", "content": rec["assistant"]},
            ],
        })

    print(f"  [router zero-leak check] max char-bigram Jaccard vs v1 router_val_60 = {max_sim_seen:.3f} (< 0.72 PASS)", flush=True)
    return train_items, val_items


def main() -> None:
    rng = random.Random(20261127)
    SFT_DIR.mkdir(parents=True, exist_ok=True)
    tok = Tokenizer.from_file(str(TOK_JSON))

    v1_router_val_60 = [json.loads(l) for l in V1_ROUTER_VAL.read_text(encoding="utf-8").splitlines() if l.strip()]
    assert len(v1_router_val_60) == 60

    mt_tr, mt_va = build_multiturn_and_rag(rng)
    code_tr, code_va, code_val_8 = build_contrastive_code(rng)
    rtr_tr, rtr_va = build_router_v2(rng, v1_router_val_60)

    train_all = mt_tr + code_tr + rtr_tr
    val_all = mt_va + code_va + rtr_va
    rng.shuffle(train_all)
    rng.shuffle(val_all)

    # Strict zero-leak check between train and all val / router_val_60 / code_val_8
    train_user_sigs = {norm_key("||".join(m["content"] for m in x["messages"] if m["role"] == "user")) for x in train_all}
    val_user_sigs = {norm_key("||".join(m["content"] for m in x["messages"] if m["role"] == "user")) for x in val_all}
    assert len(train_user_sigs & val_user_sigs) == 0, f"Train/Val signature overlap: {len(train_user_sigs & val_user_sigs)}"

    # Also verify no single user turn in router train matches router_val_60
    rtr_val_users = {norm_key(x["user"]) for x in v1_router_val_60}
    for x in train_all:
        if x["category"] == "router":
            u = norm_key(x["messages"][1]["content"])
            assert u not in rtr_val_users, f"LEAK in router train: {u}"

    # Verify code_contrast_val_8 zero overlap with train
    c8_users = {norm_key(x["user"]) for x in code_val_8}
    for x in train_all:
        for m in x["messages"]:
            if m["role"] == "user":
                assert norm_key(m["content"]) not in c8_users, f"LEAK in code_contrast_val_8: {m['content']}"

    def write_and_stat(items: list[dict[str, Any]], out_path: Path) -> dict[str, Any]:
        lens = []
        cats = Counter()
        subs = Counter()
        mt_count = 0
        with out_path.open("w", encoding="utf-8") as f:
            for it in items:
                txt = render_chatml(it["messages"])
                ids = tok.encode(txt).ids
                assert len(ids) <= 1536, f"Sequence exceeds 1536 ({len(ids)}): {it['category']}"
                n_asst = sum(1 for m in it["messages"] if m["role"] == "assistant")
                if n_asst >= 2:
                    mt_count += 1
                rec = {**it, "num_tokens": len(ids), "assistant_turns": n_asst}
                f.write(json.dumps(rec, ensure_ascii=False) + "\n")
                lens.append(len(ids))
                cats[it["category"]] += 1
                subs[f"{it['category']}:{it['sub']}"] += 1
        ls = sorted(lens)
        return {
            "count": len(items),
            "multiturn_count": mt_count,
            "multiturn_ratio_pct": round(100.0 * mt_count / max(1, len(items)), 1),
            "by_category": dict(cats),
            "by_sub": dict(subs),
            "total_tokens": sum(lens),
            "min_tokens": ls[0],
            "p50_tokens": ls[len(ls) // 2],
            "p95_tokens": ls[int(len(ls) * 0.95)],
            "max_tokens": ls[-1],
            "avg_tokens": round(sum(lens) / len(lens), 1),
        }

    tr_stat = write_and_stat(train_all, SFT_DIR / "sft_train_v2.jsonl")
    va_stat = write_and_stat(val_all, SFT_DIR / "sft_val_v2.jsonl")

    # Save held-out evaluation files
    with (SFT_DIR / "code_contrast_val_8.jsonl").open("w", encoding="utf-8") as f:
        for it in code_val_8:
            f.write(json.dumps(it, ensure_ascii=False) + "\n")

    with (SFT_DIR / "router_val_60_v2.jsonl").open("w", encoding="utf-8") as f:
        for it in rtr_va:
            f.write(json.dumps(it, ensure_ascii=False) + "\n")

    stats = {
        "train": tr_stat,
        "val": va_stat,
        "router_val_60_source": str(V1_ROUTER_VAL),
        "code_contrast_val_8_count": len(code_val_8),
        "zero_leak_verified": True,
        "sys_router_v2": SYS_ROUTER_V2,
    }
    (SFT_DIR / "sft_stats_v2.json").write_text(json.dumps(stats, ensure_ascii=False, indent=2), encoding="utf-8")

    print("=== Step v2-3.1: v2 SFT Dataset Built & Zero-Leak Verified ===", flush=True)
    print(f"  Train: {tr_stat['count']} items (multiturn={tr_stat['multiturn_count']} / {tr_stat['multiturn_ratio_pct']}%) | {tr_stat['by_category']} | tok p50/p95/max={tr_stat['p50_tokens']}/{tr_stat['p95_tokens']}/{tr_stat['max_tokens']}", flush=True)
    print(f"  Val  : {va_stat['count']} items (multiturn={va_stat['multiturn_count']} / {va_stat['multiturn_ratio_pct']}%) | {va_stat['by_category']} | tok p50/p95/max={va_stat['p50_tokens']}/{va_stat['p95_tokens']}/{va_stat['max_tokens']}", flush=True)
    print(f"  Held-out sets: router_val_60 (exact v1 60 prompts) + code_contrast_val_8 (8 prompts)", flush=True)


if __name__ == "__main__":
    main()
