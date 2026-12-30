# Cache the Linux apt packages in CI (item 446)

The apt step of the Linux jobs usually takes about 22 seconds. When an Ubuntu
mirror is slow it takes many minutes, and the required check waits for the
slowest job. In ten successful pull request runs before this change (60 apt
steps, 2026-12-28), two steps took 912 and 1006 seconds. They were 59% of all
the time spent on apt. The aim is to remove those stalls. The usual run gains
at most a few seconds.

## What changed

`.github/actions/linux-apt-deps` restores the `.deb` files from the GitHub
cache and installs them without contacting a mirror. Six jobs in `ci.yml` use
it: `linux-ui-clippy`, `linux-ui-lib-tests`, `linux-ui-build`, `linux-ui-tests`,
`linux-launch-smoke` and `carrier-live-linux` (the WebKitGTK job). The shared
UI list (21 packages) is `UI_APT_PACKAGES` at the top of `ci.yml`.

## Cache key

`linux-apt-v1-<runner OS>-<arch>-<Ubuntu release>-<package list hash>-<runner image version>`

- The hash is over the sorted names without repeats, so order and line breaks
  do not matter.
- The image version is there because the cache holds only what one runner image
  lacked. GitHub never overwrites a cache entry. Without the version, an entry
  that no longer fits would stay, and every run would try it and fall back.
- A restore may also take the newest entry with another image version. This
  covers a pull request that gets a new image before `main` does.

## Who writes

Only `main` saves, and one job per list: `linux-ui-build` for the
UI list, `linux-launch-smoke` and `carrier-live-linux` for their own. A writer
with no exact entry ignores what it restored and downloads a fresh set, so an
entry always matches its image. Pull requests only read.

## When the cache does not fit

apt gets the cached files and no package sources, so it cannot reach a mirror
for a missing one. If apt refuses the files, or a requested package is still
not installed afterwards, the step logs a warning, finishes any half-done
install and runs `apt-get update` and `apt-get install` as before. If the
mirrors also fail, the step fails, as it did before.

Cached packages can be as old as the current runner image. That is fine for
test jobs, and is one reason that nothing we ship uses this.

## Left alone

- `package-linux.yml`, `release.yml`: they build and check what we ship.
- `quill-calls.yml`: its library goes into the packages.
- `pages.yml`: the job holds the Flatpak signing key.
- `installers.yml`: it tests installing on a fresh system, and it runs rarely.

## Measure the savings

`main` must run once after the merge to fill the cache. After ten more pull
request runs, run this and compare it with the line below:

```bash
repo=shinycake/quill
for run in $(gh api "repos/$repo/actions/workflows/ci.yml/runs?event=pull_request&status=success&per_page=10" --jq '.workflow_runs[].id'); do
  gh api "repos/$repo/actions/runs/$run/jobs?per_page=100" --jq '.jobs[].steps[]?
    | select((.name | startswith("apt dependencies")) and .conclusion == "success")
    | (.completed_at | fromdate) - (.started_at | fromdate)'
done | sort -n | awk '{ t[NR] = $1; sum += $1; slow += $1 > 60 }
  END { if (NR) print NR " steps, median " t[int((NR + 1) / 2)] " s, max " t[NR] " s, over 60 s: " slow+0 ", total " sum " s" }'
```

Before: `60 steps, median 22 s, max 1006 s, over 60 s: 2, total 3239 s`.

Look at the steps over 60 seconds and the total. The slow steps are rare, so
ten runs without one are weak evidence. The log of each apt step ends with
`source=cache` or `source=mirrors`. If pull requests often show `mirrors`,
check whether the entries were evicted (the repository's cache limit is shared
with the Rust caches).

## How verified

- `scripts/test_linux_apt_deps.py` runs the script against a fake apt: key,
  hit, miss, stale files, an incomplete set, refresh and failing mirrors.
- The script also ran against real apt on Ubuntu 24.04 with a small package
  set: a miss, a hit with networking off, a missing dependency, a stale exact
  dependency, a corrupt file and an install that failed halfway.
- Each of the three full lists resolves from its downloaded files alone.
- Not yet run on a hosted runner: the cache restore and save themselves.
