"""What ci.yml must keep: the required check waits for every Linux job, and the
UI test shards run all of the one binary linux-ui-build made."""
import os
import re
import subprocess
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).parents[1]
CI = (ROOT / ".github/workflows/ci.yml").read_text()
SCCACHE = (ROOT / ".github/actions/rust-sccache/action.yml").read_text()
MAIN_ONLY = "${{ github.ref == 'refs/heads/main' }}"


def jobs():
    # No YAML parser: the runner's Python may not have one.
    parts = re.split(r"^  ([\w-]+):\n", CI[CI.index("\njobs:\n") :], flags=re.M)
    return dict(zip(parts[1::2], parts[2::2]))


JOBS = jobs()


def needs(job):
    listed = re.search(r"^    needs: (.+)$", JOBS[job], re.M)
    return re.findall(r"[\w-]+", listed[1]) if listed else []


def one(pattern, text):
    found = re.findall(pattern, text)
    assert len(found) == 1, (pattern, found)
    return found[0]


class RequiredCheck(unittest.TestCase):
    def gate(self, code="true", changes="success", guards="success", **results):
        """Run the script of the required check with these job results."""
        body = JOBS["linux"]
        script = textwrap.dedent(body.split("        run: |\n", 1)[1])
        compile_jobs = re.findall(r"needs\.([\w-]+)\.result", body.split("COMPILE:", 1)[1])
        usual = "success" if code == "true" else "skipped"
        return subprocess.run(
            ["bash", "-e", "-c", script],
            env={
                "PATH": os.environ["PATH"],
                "CHANGES": changes,
                "CODE": code,
                "GUARDS": guards,
                "COMPILE": "\n".join(
                    results.get(job.replace("-", "_"), usual) for job in compile_jobs
                ),
            },
            capture_output=True,
        ).returncode

    def test_waits_for_every_linux_job_of_a_pull_request(self):
        linux = {
            name
            for name, body in JOBS.items()
            if name.startswith("linux-") and "if: github.event_name == 'push'" not in body
        }
        self.assertEqual(set(needs("linux")), linux | {"changes"})

    def test_reads_the_result_of_every_job_it_waits_for(self):
        for job in needs("linux"):
            self.assertIn("${{ needs.%s.result }}" % job, JOBS["linux"])

    def test_passes_when_all_passed_or_no_code_changed(self):
        self.assertEqual(self.gate(), 0)
        self.assertEqual(self.gate(code="false"), 0)

    def test_fails_when_the_ui_build_fails_and_its_shards_are_skipped(self):
        self.assertNotEqual(self.gate(linux_ui_build="failure", linux_ui_tests="skipped"), 0)

    def test_fails_when_shards_are_skipped_failed_or_cancelled(self):
        for result in ("skipped", "failure", "cancelled"):
            with self.subTest(result=result):
                self.assertNotEqual(self.gate(linux_ui_tests=result), 0)

    def test_fails_without_an_answer_about_the_change(self):
        self.assertNotEqual(self.gate(code=""), 0)
        self.assertNotEqual(self.gate(changes="failure"), 0)
        self.assertNotEqual(self.gate(guards="failure"), 0)


class UiShards(unittest.TestCase):
    build = JOBS["linux-ui-build"]
    tests = JOBS["linux-ui-tests"]

    def test_the_partitions_cover_the_suite(self):
        shards = [int(n) for n in one(r"shard: \[([\d, ]+)\]", self.tests).split(",")]
        total = int(one(r"--partition count:\$\{\{ matrix\.shard \}\}/(\d+)", self.tests))
        self.assertEqual(shards, list(range(1, total + 1)))
        self.assertIn("(${{ matrix.shard }}/%d)" % total, self.tests)

    def test_one_job_compiles_and_every_shard_runs_its_archive(self):
        self.assertIn("linux-ui-build", needs("linux-ui-tests"))
        self.assertIn("cargo nextest archive", self.build)
        self.assertNotRegex(self.tests, r"\bcargo (build|test|nextest)\b(?!`)")
        archive = r'--archive-file "\$RUNNER_TEMP/([\w.-]+)"'
        name = one(archive, self.build)
        self.assertEqual(one(archive, self.tests), name)
        self.assertIn("path: ${{ runner.temp }}/" + name, self.build)
        artifact = r"-artifact@v\d+\n        with:\n          name: (\S+)"
        self.assertEqual(one(artifact, self.build), one(artifact, self.tests))

    def test_the_archive_is_read_by_the_nextest_that_wrote_it(self):
        version = r"cargo-nextest@([\d.]+)"
        self.assertEqual(one(version, self.build), one(version, self.tests))

    def test_no_filter_or_retry_hides_a_test(self):
        self.assertNotRegex(self.build + self.tests, r" -E |--filterset|--skip|--retries")
        self.assertIn("--no-fail-fast", self.tests)

    def test_only_the_embedded_files_lose_debug_assertions(self):
        # With them on, rust-embed reads the files from ~/.cargo at run time,
        # which a shard does not have. Every crate that embeds needs it off.
        lock = (ROOT / "Cargo.lock").read_text().split("[[package]]")
        embeds = {
            re.search(r'name = "(.+)"', package)[1]
            for package in lock
            if re.search(r'^ "rust-embed( .+)?",$', package, re.M)
        }
        off = re.findall(r"package\.([\w-]+)\.debug-assertions=false'", self.build)
        self.assertEqual(sorted(off), sorted(embeds | {"rust-embed"}))
        self.assertEqual(self.build.count("debug-assertions"), len(off))
        self.assertNotRegex(self.build, r"overflow-checks|--release")


class Caches(unittest.TestCase):
    def test_only_main_writes(self):
        for name, body in JOBS.items():
            for value in re.findall(r"^\s+save(?:-if)?: (.+)$", body, re.M):
                with self.subTest(job=name):
                    self.assertIn(value, (MAIN_ONLY, "false"))

    def test_each_sccache_store_has_one_writer_and_follows_rust_cache(self):
        # rust-cache hashes RUSTC_WRAPPER into its key, which must be the same
        # on main and on pull requests.
        stores = []
        for name, body in JOBS.items():
            if "actions/rust-sccache" in body:
                stores.append(one(r"rust-sccache\n        with:\n          name: (\S+)", body))
                with self.subTest(job=name):
                    self.assertLess(body.index("rust-cache@"), body.index("rust-sccache"))
        self.assertTrue(stores)
        self.assertEqual(len(stores), len(set(stores)))

    def test_a_pull_request_only_restores_the_sccache_store(self):
        steps = SCCACHE.split("\n    - ")
        writes = [s for s in steps if re.search(r"uses: actions/cache(/save)?@", s)]
        self.assertEqual(len(writes), 1)
        self.assertIn("if: inputs.save == 'true'", writes[0])


class ForkPullRequests(unittest.TestCase):
    def test_no_secret_but_the_automatic_token(self):
        self.assertEqual(set(re.findall(r"secrets\.(\w+)", CI + SCCACHE)), {"GITHUB_TOKEN"})
        self.assertNotIn("pull_request_target", CI)


if __name__ == "__main__":
    unittest.main()
