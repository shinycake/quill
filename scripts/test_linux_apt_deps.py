"""The cache action behind the Linux apt steps, run against a fake apt."""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).parents[1] / ".github/actions/linux-apt-deps/linux-apt-deps.sh"

# The fakes keep the installed packages as files in $FAKE/installed. A .deb
# holds the name it installs, or "stale" when apt must refuse it.
APT_GET = """#!/bin/bash
echo "$*" >> "$FAKE/calls"
case "$1" in
  update) exit "${UPDATE_EXIT:-0}" ;;
  install) ;;
  *) exit 2 ;;
esac
shift
archives= debs=() names=()
for arg in "$@"; do
  case "$arg" in
    Dir::Cache::archives=*) archives="${arg#*=}" ;;
    -* | *::*) ;;
    *.deb) debs+=("$arg") ;;
    *) names+=("$arg") ;;
  esac
done
# Real apt will not take local files with this option either.
[[ ${#debs[@]} -gt 0 && " $* " == *" --no-download "* ]] && exit 100
for deb in "${debs[@]}"; do
  grep -q stale "$deb" && { echo "E: Unmet dependencies" >&2; exit 100; }
done
for deb in "${debs[@]}"; do touch "$FAKE/installed/$(cat "$deb")"; done
for name in "${names[@]}"; do
  [ -e "$FAKE/installed/$name" ] || echo "$name" > "$archives/${name}_2_amd64.deb"
  touch "$FAKE/installed/$name"
done
"""
FAKES = {
    "sudo": '#!/bin/bash\nexec "$@"\n',
    "apt-get": APT_GET,
    "dpkg": "#!/bin/bash\n",
    "dpkg-query": '#!/bin/bash\n[ -e "$FAKE/installed/${@: -1}" ] && echo -n installed\n',
}


class Action(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.debs = self.root / "home/.cache/linux-apt-deps"
        (self.root / "bin").mkdir()
        (self.root / "installed").mkdir()
        for name, text in FAKES.items():
            path = self.root / "bin" / name
            path.write_text(text)
            path.chmod(0o755)
        (self.root / "os-release").write_text('ID=ubuntu\nVERSION_ID="24.04"\n')

    def run_step(self, step, packages, **env):
        output = self.root / "output"
        output.write_text("")
        done = subprocess.run(
            ["bash", str(SCRIPT), step],
            env={
                "PATH": f"{self.root / 'bin'}:{os.environ['PATH']}",
                "HOME": str(self.root / "home"),
                "FAKE": str(self.root),
                "GITHUB_OUTPUT": str(output),
                "OS_RELEASE": str(self.root / "os-release"),
                "RUNNER_OS": "Linux",
                "RUNNER_ARCH": "X64",
                "ImageVersion": "20261220.1",
                "PACKAGES": packages,
                **env,
            },
            capture_output=True,
            text=True,
        )
        outputs = dict(line.split("=", 1) for line in output.read_text().splitlines())
        return done, outputs

    def cached(self, **debs):
        self.debs.mkdir(parents=True)
        for name, text in debs.items():
            (self.debs / f"{name}_1_amd64.deb").write_text(text)

    def installed(self):
        return {p.name for p in (self.root / "installed").iterdir()}

    def updated(self):
        return "update\n" in (self.root / "calls").read_text()

    def key(self, packages, **env):
        done, outputs = self.run_step("key", packages, **env)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertTrue(outputs["key"].startswith(outputs["prefix"]))
        return outputs

    def test_key_ignores_order_layout_and_repeats(self):
        self.assertEqual(self.key("lld cmake"), self.key("cmake\n  lld cmake\n"))

    def test_prefix_follows_packages_os_release_and_arch(self):
        base = self.key("lld")["prefix"]
        self.assertIn("Linux-X64-ubuntu24.04-", base)
        self.assertNotEqual(base, self.key("lld nasm")["prefix"])
        self.assertNotEqual(base, self.key("lld", RUNNER_ARCH="ARM64")["prefix"])
        (self.root / "os-release").write_text('ID=ubuntu\nVERSION_ID="26.04"\n')
        self.assertNotEqual(base, self.key("lld")["prefix"])

    def test_new_image_changes_the_key_but_not_the_prefix(self):
        old, new = self.key("lld"), self.key("lld", ImageVersion="20261227.1")
        self.assertNotEqual(old["key"], new["key"])
        self.assertEqual(old["prefix"], new["prefix"])

    def test_miss_uses_the_mirrors_and_keeps_the_debs(self):
        done, outputs = self.run_step("install", "lld nasm")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(outputs, {"source": "mirrors", "debs": "2"})
        self.assertEqual(self.installed(), {"lld", "nasm"})
        self.assertFalse((self.debs / "partial").exists())

    def test_hit_never_reaches_the_mirrors(self):
        self.cached(lld="lld", nasm="nasm")
        done, outputs = self.run_step("install", "lld nasm")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(outputs["source"], "cache")
        self.assertEqual(self.installed(), {"lld", "nasm"})
        self.assertFalse(self.updated())

    def test_stale_debs_fall_back(self):
        self.cached(lld="stale")
        done, outputs = self.run_step("install", "lld")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(outputs, {"source": "mirrors", "debs": "1"})
        self.assertEqual(self.installed(), {"lld"})
        self.assertIn("::warning::", done.stdout)

    def test_debs_that_lack_a_package_fall_back(self):
        self.cached(lld="lld")
        done, outputs = self.run_step("install", "lld nasm")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(outputs["source"], "mirrors")
        self.assertEqual(self.installed(), {"lld", "nasm"})

    def test_refresh_replaces_restored_debs(self):
        self.cached(lld="lld", old="old")
        done, outputs = self.run_step("install", "lld", REFRESH="true")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(outputs, {"source": "mirrors", "debs": "1"})
        self.assertEqual(self.installed(), {"lld"})

    def test_failing_mirrors_fail_the_step(self):
        done, _ = self.run_step("install", "lld", UPDATE_EXIT="100")
        self.assertNotEqual(done.returncode, 0)

    def test_bad_package_lists_are_refused(self):
        for packages in ("", " \n", "lld --allow-downgrades", "../x.deb"):
            with self.subTest(packages=packages):
                done, _ = self.run_step("install", packages)
                self.assertNotEqual(done.returncode, 0)
                self.assertFalse((self.root / "calls").exists())


if __name__ == "__main__":
    unittest.main()
