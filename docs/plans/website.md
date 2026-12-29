# Website

The home page and documentation for `https://syncmax.shiroorkar.com/`. The
files are in [site/](../../site/). Online since 2026-12-29 (V: the four
live files match `main`).

Labels: V = verified, A = assumed, U = unknown.

## What is there

| File | What it is |
|---|---|
| `site/index.html` | Home page: what Syncmax does, downloads, how far along it is |
| `site/help/index.html` | Documentation, one page |
| `site/style.css` | Both pages, light and dark, from [DESIGN.md](../DESIGN.md) |
| `site/icon.svg` | A copy of `app/icon/icon.svg` |

There is no script and no build step. A content security policy in each page
blocks outside requests.

See it on this PC, then open `http://127.0.0.1:48217/`:

```powershell
python -m http.server 48217 --bind 127.0.0.1 --directory site
```

## Keep these true

The pages make claims that code changes can break. Change the page in the
same commit as the code.

| Claim on the page | Where it comes from (V, read 2026-12-28 at 0.2.14) |
|---|---|
| No relay; devices must be on the same network | `RelayMode::Disabled` in `crates/net/src/lib.rs` |
| Devices keep the PC's address from pairing | `addr` of `PeerConf` in `crates/daemon/src/config.rs`; `dial_loop` in `crates/daemon/src/daemon.rs` |
| A phone does not take connections | `pair_show` in `crates/app/src/pair.rs` |
| A code works once, for five minutes | `answer` in `crates/daemon/src/pairing.rs`; `pairWaitSecs` in `app/lib/src/ui/pair_show_page.dart` |
| Old versions are kept only where a change came in | `add_history` is called in `apply.rs`, `resolve.rs` and `direction.rs` of `crates/engine/src/`, and since 0.2.17 in `remove.rs` for Delete everywhere, never in `scan.rs` |
| Delete everywhere and Remove from this device (V, read 2026-12-29 at 0.2.17) | D47; `crates/engine/src/remove.rs`; `_menuItems` in `app/lib/src/ui/files_page.dart` |
| When a big change is held back | `guard_blocks` in `crates/engine/src/apply.rs` |
| Keys are ordinary files | [SECURITY.md](../SECURITY.md), rows 7 and 17 |
| No way to cut off a lost device from another one | D30: removal does not revoke a device |
| What was tested on real phones | [PENDING.md](../PENDING.md), "Waiting on the user" |

Not tried by hand (A, from the code): the "You lost the device" steps, and
that Windows Firewall asks on the first start.

## Where to host it

**Recommendation: GitHub Pages from this repo.**

| Option | For | Against |
|---|---|---|
| GitHub Pages | Free for public repos (V, GitHub's docs, 2026-12-28); same as Readmax; no new account or token | Soft limit of 100 GB a month |
| Cloudflare Pages | Same as Notemax; the domain is there already | Needs a project, and a token or access to the repo |
| Netlify | Simple uploads | A new account |

The limit is far away: the whole site is about 40 KB, and downloads come
from GitHub releases, not from Pages. Past the limit GitHub may write an
email or slow the site down. It does not charge.

## Does a push publish anything?

No. `site.yml` publishes with each release, or when someone starts it by
hand. `ios-spike.yml` starts only by hand.

A release runs on its tag, but the `github-pages` environment lets only
`main` publish (V, GitHub's API, 2026-12-29). So the release run starts
`site.yml` again on `main`, and that run publishes. GitHub's docs allow
this with the built-in token (V). The whole path has not run yet (A): check
it at the first release after 0.2.18.

## Steps for the user

All done on 2026-12-29 (V: the site opens over HTTPS). GitHub's
certificate runs to 2027-03-29; GitHub renews it by itself (A).

Do these after the pages are on `main`. Button names are from GitHub's docs
and Readmax's setup; Cloudflare's are assumed.

1. **Turn Pages on.** Open
   `https://github.com/vaibhavshiroorkar/syncmax/settings/pages`. Under
   "Build and deployment", set Source to **GitHub Actions**.
2. **Name the domain.** On the same page, under "Custom domain", type
   `syncmax.shiroorkar.com` and choose Save. Do this before step 3, so
   nobody else can claim the name. A DNS warning is normal for now.
3. **Add one DNS record.** In Cloudflare: `shiroorkar.com`, DNS, Records,
   Add record.
   - Type: `CNAME`
   - Name: `syncmax`
   - Target: `vaibhavshiroorkar.github.io`
   - Proxy status: **DNS only** (gray cloud), so GitHub can make the
     certificate.
4. **Publish.** Open
   `https://github.com/vaibhavshiroorkar/syncmax/actions/workflows/site.yml`,
   choose **Run workflow**, then the green button.
5. **Turn on HTTPS.** Back on the Pages settings, tick **Enforce HTTPS**
   once GitHub allows it. The certificate can take up to a day (A).

Later changes to `site/` go online with the next release, or when step 4 is
repeated.

To take the site down: Pages settings, Unpublish site, then delete the DNS
record.

### The wildcard record

`shiroorkar.com` has a wildcard record: every unused name, such as
`zzqq-none.shiroorkar.com`, goes to `pixie.porkbun.com`, a Porkbun page (V,
nslookup, 2026-12-28). So `syncmax.shiroorkar.com` opens that page today.
Step 3 wins over the wildcard, so it is not in the way. GitHub's docs still
advise against wildcard records. If nothing needs it, delete the record
named `*` in Cloudflare.
