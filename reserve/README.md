# reserve/ — 名前確保（scrivo）用の一時ディレクトリ

`scrivo` を各レジストリで押さえるための**使い捨てスタブ一式**。publish して名前を確保したら、この
ディレクトリは削除して構いません（本体は Phase 0 の scaffold 時にリポジトリルートへ作られ、スタブ版を
バージョンアップで上書きします）。

> 各ファイルの `repository` / URL は `https://github.com/igarinpiano/scrivo` を**仮置き**しています。
> あなたの実際の GitHub ユーザ/組織に合わせて書き換えてください。

## 確保の順番（おすすめ）

1. **GitHub**（無料・即時）: 自アカウント配下に `scrivo` リポジトリを作成（private 可）。
   組織ハンドル `github.com/scrivo` は既存 Scrivo CMS が使用中 → **`<user>/scrivo`** を使う。
2. **crates.io**（最優先）: `reserve/crates.io/` から publish。
3. **npm**: `reserve/npm/` から publish。
4. **Homebrew**（後回しでOK）: 事前予約不要。リリース後に tap 経由（テンプレ `reserve/homebrew/`）。

---

## crates.io（最優先）
前提: crates.io アカウント + **メール認証済み** + API トークン。

```sh
cargo login <https://crates.io/settings/tokens で発行したトークン>
cd reserve/crates.io
cargo publish --dry-run   # 内容を検証
cargo publish             # 公開 = 名前を恒久確保
```

- 公開したバージョンは**削除不可**（yank のみ）。これで名前が確保される。
- 中身ゼロの純粋な名前取りは規約違反になりうるため、最小の実体（bin スタブ + README + license 表記）入り。
- 本体を作ったら version を上げて再 publish すれば置き換わる。

## npm
前提: npm アカウント + メール認証済み（2FA 有効なら OTP 入力）。

```sh
cd reserve/npm
chmod +x bin/scrivo.js     # 実行ビットを付与（保険）
npm whoami || npm login
npm publish                # unscoped の public パッケージは既定で公開される
```

## Homebrew（後回しでOK）
- Homebrew に「事前予約」は無い。配布は次のいずれか:
  - **自分の tap**: `github.com/igarinpiano/homebrew-scrivo` に `Formula/scrivo.rb` を置く
    → 利用者は `brew install igarinpiano/scrivo/scrivo`。
  - **homebrew-core**: 安定版リリース + 一定の知名度（stars/forks/watchers 等）が必要。将来。
- 今できる衝突チェック: `brew info scrivo`（同名 formula が無いか）。
- テンプレ formula: `reserve/homebrew/scrivo.rb`（URL / sha256 はリリース後に埋める）。

## PyPI（任意の保険）
将来 Python 補助ツールを出す可能性があるなら、同様にスタブで `scrivo` を確保しておくと安全。
