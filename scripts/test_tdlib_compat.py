"""Tests for scripts/tdlib_compat.py: python3 -m unittest discover -s scripts -p 'test_tdlib_compat.py'"""
import json
import os
import shutil
import sys
import tempfile
import unittest
import xml.dom.minidom
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import tdlib_compat as tc  # noqa: E402

REPO = Path(__file__).resolve().parent.parent

PINS = '''
pub const TDLIB_GIT_COMMIT: &str = "abc123";
pub const TDLIB_CMAKE_VERSION: &str = "9.9.9";
pub const TDLIB_MTPROTO_LAYER: u32 = 301;
pub const TD_API_TL_SHA256: &str =
    "SHA";
'''

SCHEMA = """double ? = Double;
vector {t:Type} # [ t ] = Vector t;

//@description An object of this type can be returned on every function call, in case of an error
//@code Error code @message Error message
error code:int32 message:string = Error;

//@class Update @description Contains notifications about data changes

//@description A new message was received @message The new message
updateNewMessage message:message = Update;

//@description A new inline query was received; for bots only @id Query identifier
updateNewInlineQuery id:int64 = Update;

//@description An update about sync state; Can be called synchronously @flag Bool
updateSyncState flag:Bool = Update;

//@description An update only for official mobile apps; for official mobile applications only @mode int32
updateMobileVerify mode:int32 = Update;

//@description A simple object containing a number; for testing only @value Number
testInt value:int32 = TestInt;

---functions---

//@description Sends a message. Returns the sent message
//@chat_id Target chat @reply_markup Markup for replying to the message; pass null if none; for bots only
sendMessage chat_id:int53 reply_markup:ReplyMarkup = Message;

//@description Parses text entities. Can be called synchronously
parseText text:string = Ok;

//@description Returns a story @story_id Story identifier
getStory story_id:int32 = Story;

//@description Returns a local helper value. Can be called synchronously
getSyncHelper = Ok;

//@description Registers a device push token. Can be called synchronously
getPushToken = Ok;

//@description Checks official-only feature; for official apps only
checkOfficialOnly = Ok;

//@description Checks Passport element
getPassportItem = Ok;

//@description Sets the result of an inline query; for bots only @inline_query_id Identifier
answerInlineQuery inline_query_id:int64 = Ok;

//@description Returns the TON wallet balance
getTonWalletBalance = Ok;

//@description Does nothing; for testing only. This is an offline method
testCallEmpty = Ok;

//@description Returns a proxy list
getProxies = Proxies;
"""

POLICY = '''
const TON_WALLET: &[&str] = &[
    "TonWallet",
    // a comment with "NotAWord" in it
    "OnChain",
];
'''

MANIFEST = {
    "excluded": [
        {"id": "ton", "label": "TON & <Wallet>", "rule": "policy-words", "reason": "r"},
        {"id": "bots", "label": "Bot-only", "rule": "description:; for bots only", "reason": "r"},
        {"id": "tests", "label": "Self-tests", "rule": "description:for testing only", "reason": "r"},
    ],
    "skipped": [
        {
            "id": "official",
            "label": "Official-only",
            "short_label": "Official",
            "reason": "Official apps only",
            "rules": {"descriptions_ci": ["for official"], "names": ["parseText"]},
        },
        {
            "id": "native",
            "label": "Native helpers",
            "short_label": "Native",
            "reason": "Handled natively",
            "rules": {"descriptions": ["Can be called synchronously"], "names": ["updateSyncState"]},
        },
        {
            "id": "mobile",
            "label": "Mobile-only",
            "short_label": "Mobile",
            "reason": "Mobile only",
            "rules": {"names": ["getPushToken", "updateMobileVerify"]},
        },
        {
            "id": "passport",
            "label": "Passport",
            "short_label": "Passport",
            "reason": "Passport",
            "rules": {"patterns": ["Passport"]},
        },
    ],
    "fallback": "system",
    "display": ["messaging", "stories", "system"],
    "domains": [
        {"id": "stories", "label": "Stories", "blurb": "b", "match": ["Story"],
         "highlights": [{"text": "Stories", "methods": ["getStory"]}]},
        {"id": "messaging", "label": "Messages & \"chats\"", "blurb": "b", "match": ["Message"],
         "highlights": [{"text": "Sends", "methods": ["sendMessage"]},
                        {"text": "Absent", "file": "src/nope.rs", "pattern": "x"}]},
        {"id": "system", "label": "System", "blurb": "b", "match": [], "highlights": []},
    ],
}


def write_tree(root, files):
    for rel, text in files.items():
        p = Path(root) / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")


def fixture_tree(root):
    import hashlib

    schema_hash = hashlib.sha256(SCHEMA.encode()).hexdigest()
    write_tree(root, {
        tc.PINS: PINS.replace('"SHA"', f'"{schema_hash}"'),
        tc.SCHEMA: SCHEMA,
        tc.PREVIOUS_NAMES: "# version: 9.9.8\n# commit: old\nf sendMessage\nc error\nc updateNewMessage\nf removedMethod\n",
        tc.POLICY: POLICY,
        tc.MANIFEST: json.dumps(MANIFEST),
        "src/telegram/requests.rs": (
            'fn a() { json!({"@type": "sendMessage"}); json!({"@type": "parseText"}); }\n'
            'fn b() { match t { "updateNewMessage" => {}, "updateSyncState" => {} } }\n'
        ),
        "src/ui/demo/fake.rs": 'json!({"@type": "getProxies"})\n',
        "src/story_tests.rs": 'json!({"@type": "getStory"})\n',
        "src/story.rs": '// json!({"@type": "getStory"})\nfn x() {}\n#[cfg(test)]\nmod tests {\n  json!({"@type": "getStory"});\n}\n',
    })


class ParseTests(unittest.TestCase):
    def test_pins(self):
        pins = tc.parse_pins(PINS)
        self.assertEqual(pins, {"version": "9.9.9", "commit": "abc123", "mtproto_layer": 301, "schema_sha256": "SHA"})

    def test_pins_missing_layer_fails(self):
        with self.assertRaises(ValueError):
            tc.parse_pins(PINS.replace("TDLIB_MTPROTO_LAYER", "OTHER"))

    def test_real_pins(self):
        pins = tc.parse_pins((REPO / tc.PINS).read_text(encoding="utf-8"))
        self.assertRegex(pins["version"], r"^\d+\.\d+\.\d+$")
        self.assertRegex(pins["commit"], r"^[0-9a-f]{40}$")
        self.assertGreater(pins["mtproto_layer"], 200)

    def test_schema(self):
        s = tc.parse_schema(SCHEMA)
        self.assertEqual(
            [e["name"] for e in s["constructors"]],
            ["error", "updateNewMessage", "updateNewInlineQuery", "updateSyncState", "updateMobileVerify", "testInt"],
        )
        self.assertEqual(
            [e["name"] for e in s["functions"]],
            [
                "sendMessage", "parseText", "getStory", "getSyncHelper", "getPushToken",
                "checkOfficialOnly", "getPassportItem", "answerInlineQuery",
                "getTonWalletBalance", "testCallEmpty", "getProxies",
            ],
        )
        send = s["functions"][0]
        self.assertEqual(send["result"], "Message")
        # A parameter that is for bots only doesn't make the method bot-only.
        self.assertNotIn("for bots only", send["description"])
        self.assertIn("for bots only", s["functions"][7]["description"])
        self.assertEqual(
            [e["name"] for e in s["constructors"] if tc.is_update(e)],
            ["updateNewMessage", "updateNewInlineQuery", "updateSyncState", "updateMobileVerify"],
        )

    def test_schema_without_functions_fails(self):
        with self.assertRaises(ValueError):
            tc.parse_schema("error = Error;")

    def test_real_schema(self):
        s = tc.parse_schema((REPO / tc.SCHEMA).read_text(encoding="utf-8"))
        self.assertGreater(len(s["functions"]), 1000)
        self.assertGreater(len(s["constructors"]), 2000)
        names = [e["name"] for e in s["functions"]]
        self.assertEqual(len(names), len(set(names)))

    def test_previous_names_round_trip(self):
        s = tc.parse_schema(SCHEMA)
        meta, names = tc.parse_previous_names(tc.snapshot_names(s, "1.0", "c0ffee"))
        self.assertEqual(meta, {"version": "1.0", "commit": "c0ffee"})
        self.assertEqual(names["functions"], {e["name"] for e in s["functions"]})
        self.assertEqual(names["constructors"], {e["name"] for e in s["constructors"]})

    def test_policy_words_skip_comments(self):
        self.assertEqual(tc.parse_policy_words(POLICY), ["TonWallet", "OnChain"])

    def test_real_policy_words(self):
        words = tc.parse_policy_words((REPO / tc.POLICY).read_text(encoding="utf-8"))
        self.assertIn("TonWallet", words)
        self.assertIn("TonConnect", words)


class ScanTests(unittest.TestCase):
    def test_scanned_paths(self):
        self.assertTrue(tc.is_scanned("src/telegram/requests/chats.rs"))
        for rel in ["src/pins.rs", "src/agent/tools/td_policy.rs", "src/a/tests/x.rs", "src/a/tests.rs",
                    "src/a/tests_messages.rs", "src/a/x_tests.rs", "src/a/x_tests_more.rs",
                    "src/ui/demo/x.rs", "src/ui/showcase_demo.rs", "src/a/readme.md"]:
            self.assertFalse(tc.is_scanned(rel), rel)

    def test_requests_and_strings(self):
        code = '''
        // "@type": "commentedOut"
        let a = json!({"@type": "getChats", "limit": 5});
        let b = json!({"@type":"getChat"});
        let c = json!({"@type": if r { "readAllChatReactions" } else { "readAllChatMentions" }});
        match kind { "updateChatTitle" => {} }
        #[cfg(test)]
        mod tests { json!({"@type": "inTests"}); }
        '''
        # The #[cfg(test)] detection is anchored at line start, as rustfmt writes it.
        code = "\n".join(line.strip() for line in code.splitlines())
        requests, strings = tc.scan_source(code)
        self.assertEqual(requests, {"getChats", "getChat", "readAllChatReactions", "readAllChatMentions"})
        self.assertIn("updateChatTitle", strings)
        self.assertNotIn("inTests", strings)
        self.assertNotIn("commentedOut", strings)


class ReportTests(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.root)
        fixture_tree(self.root)
        env = mock.patch.dict(os.environ, {"GITHUB_SHA": "f" * 40, "SOURCE_DATE_EPOCH": "0"})
        env.start()
        self.addCleanup(env.stop)

    def generate(self, out):
        return tc.generate(self.root, Path(self.root) / out)

    def test_counts_and_skipped_invariants(self):
        r = self.generate("out")
        self.assertEqual(r["tdlib"]["mtproto_layer"], 301)
        self.assertEqual(r["generated_at"], "1970-01-01T00:00:00Z")
        doms = {d["id"]: d for d in r["domains"]}
        self.assertEqual([d["id"] for d in r["domains"]], ["messaging", "stories", "system"])
        # messaging: sendMessage is used; updateNewMessage is handled.
        self.assertEqual(
            doms["messaging"]["methods"],
            {"total": 1, "used": 1, "skipped": 0, "remaining": 0, "applicable": 1, "percent": 100.0, "desktop_percent": 100.0},
        )
        self.assertEqual(
            doms["messaging"]["updates"],
            {"total": 1, "handled": 1, "skipped": 0, "remaining": 0, "applicable": 1, "percent": 100.0, "desktop_percent": 100.0},
        )
        # stories: getStory only in tests, comments, and cfg(test).
        self.assertEqual(
            doms["stories"]["methods"],
            {"total": 1, "used": 0, "skipped": 0, "remaining": 1, "applicable": 1, "percent": 0.0, "desktop_percent": 0.0},
        )
        self.assertEqual(doms["stories"]["gaps"]["unused_methods"], ["getStory"])
        # system: parseText is used (overrides native+official skipped rules!);
        # getProxies only in demo (remaining);
        # checkOfficialOnly (official), getSyncHelper (native), getPushToken (mobile over native), getPassportItem (passport).
        # updates: updateSyncState is handled (overrides native skipped rule!), updateMobileVerify is mobile (over official).
        self.assertEqual(
            doms["system"]["methods"],
            {"total": 6, "used": 1, "skipped": 4, "remaining": 1, "applicable": 2, "percent": 16.7, "desktop_percent": 50.0},
        )
        self.assertEqual(doms["system"]["gaps"]["unused_methods"], ["getProxies"])
        self.assertEqual(
            doms["system"]["updates"],
            {"total": 2, "handled": 1, "skipped": 1, "remaining": 0, "applicable": 1, "percent": 50.0, "desktop_percent": 100.0},
        )
        sys_skip = {s["id"]: s for s in doms["system"]["skipped"]}
        self.assertEqual(sys_skip["official"]["methods"], ["checkOfficialOnly"])
        self.assertEqual(sys_skip["native"]["methods"], ["getSyncHelper"])
        self.assertEqual(sys_skip["native"]["updates"], [])  # updateSyncState is handled so NOT skipped!
        self.assertEqual(sys_skip["mobile"]["methods"], ["getPushToken"])  # exact name beats native description!
        self.assertEqual(sys_skip["mobile"]["updates"], ["updateMobileVerify"])  # exact name beats official description!
        self.assertEqual(sys_skip["passport"]["methods"], ["getPassportItem"])
        # parseText is used, so it must NOT appear in skipped or gaps.
        all_skipped_m = {m for s in doms["system"]["skipped"] for m in s["methods"]}
        self.assertNotIn("parseText", all_skipped_m)
        self.assertNotIn("parseText", doms["system"]["gaps"]["unused_methods"])

        ex = {e["id"]: e for e in r["excluded"]}
        self.assertEqual((ex["ton"]["methods"], ex["bots"]["methods"], ex["bots"]["updates"], ex["tests"]["methods"]), (1, 1, 1, 1))
        self.assertEqual(set(ex), {"ton", "bots", "tests"})
        s = r["summary"]
        self.assertEqual((s["client_methods"], s["methods_used"], s["skipped_methods"], s["remaining_methods"], s["desktop_methods"], s["excluded_methods"]), (8, 2, 4, 2, 4, 3))
        self.assertEqual(s["desktop_percent"], 50.0)
        self.assertEqual((s["client_updates"], s["updates_handled"], s["skipped_updates"], s["remaining_updates"], s["desktop_updates"], s["excluded_updates"]), (3, 2, 1, 0, 2, 1))
        self.assertEqual(s["desktop_updates_percent"], 100.0)
        self.assertEqual(s["client_methods"] + s["excluded_methods"], r["schema"]["functions"])
        self.assertEqual(tc.check(self.root)["summary"], s)

    def test_excluded_beats_skipped(self):
        schema_extra = SCHEMA.replace(
            "//@description Returns a proxy list\ngetProxies = Proxies;",
            "//@description Returns passport info; for bots only\ngetPassportBot = Ok;\n\n//@description Returns a proxy list\ngetProxies = Proxies;",
        )
        import hashlib
        schema_hash = hashlib.sha256(schema_extra.encode()).hexdigest()
        write_tree(self.root, {
            tc.SCHEMA: schema_extra,
            tc.PINS: PINS.replace('"SHA"', f'"{schema_hash}"'),
        })
        r = tc.check(self.root)
        ex = {e["id"]: e for e in r["excluded"]}
        self.assertIn("getPassportBot", ex["bots"]["examples"])
        sys_dom = next(d for d in r["domains"] if d["id"] == "system")
        self.assertNotIn("getPassportBot", [m for s in sys_dom["skipped"] for m in s["methods"]])

    def test_recent_and_highlights(self):
        r = self.generate("out")
        doms = {d["id"]: d for d in r["domains"]}
        self.assertEqual(r["since_previous"]["version"], "9.9.8")
        self.assertEqual(r["since_previous"]["removed"], 1)
        self.assertEqual(doms["stories"]["recent"], [{"name": "getStory", "kind": "method", "used": False}])
        self.assertEqual(doms["messaging"]["recent"], [])
        self.assertEqual(doms["messaging"]["highlights"], ["Sends"])
        self.assertEqual(doms["stories"]["highlights"], [])
        self.assertEqual(
            r["provenance"]["unmatched_highlights"],
            [{"domain": "stories", "text": "Stories"}, {"domain": "messaging", "text": "Absent"}],
        )

    def test_schema_hash_mismatch_fails(self):
        (Path(self.root) / tc.SCHEMA).write_text(SCHEMA + "\n", encoding="utf-8")
        with self.assertRaises(ValueError):
            self.generate("out")

    def test_check_fails_when_skipped_name_missing_from_schema(self):
        bad = json.loads(json.dumps(MANIFEST))
        bad["skipped"][0]["rules"]["names"].append("nonExistentMethodName")
        (Path(self.root) / tc.MANIFEST).write_text(json.dumps(bad), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "nonExistentMethodName"):
            tc.check(self.root)

    def test_manifest_validation_rejects_bad_skipped(self):
        bad = json.loads(json.dumps(MANIFEST))
        bad["skipped"].append({"id": "official", "label": "Dup", "reason": "r", "rules": {"names": ["getProxies"]}})
        with self.assertRaisesRegex(ValueError, "duplicate skipped"):
            tc.load_manifest(json.dumps(bad))

        bad2 = json.loads(json.dumps(MANIFEST))
        bad2["skipped"][0]["rules"]["unknown_key"] = ["x"]
        with self.assertRaisesRegex(ValueError, "unknown rule keys"):
            tc.load_manifest(json.dumps(bad2))

        bad3 = json.loads(json.dumps(MANIFEST))
        bad3["skipped"][1]["rules"]["names"].append("parseText")
        with self.assertRaisesRegex(ValueError, "parseText"):
            tc.load_manifest(json.dumps(bad3))

    def test_outputs_are_valid_and_deterministic(self):
        with mock.patch("sys.stdout"):
            self.assertEqual(tc.main(["generate", "--root", self.root, "--out-dir", str(Path(self.root) / "a"), "--generated-at", "2026-01-02T03:04:05Z"]), 0)
            self.assertEqual(tc.main(["generate", "--root", self.root, "--out-dir", str(Path(self.root) / "b"), "--generated-at", "2026-01-02T03:04:05Z"]), 0)
        for name in ["tdlib-compat.json", "tdlib-compat-dark.svg", "tdlib-compat-light.svg"]:
            a = (Path(self.root) / "a" / name).read_bytes()
            self.assertEqual(a, (Path(self.root) / "b" / name).read_bytes(), name)
        rep = json.loads((Path(self.root) / "a" / "tdlib-compat.json").read_text(encoding="utf-8"))
        self.assertEqual(rep["generated_at"], "2026-01-02T03:04:05Z")
        for theme, bg in (("dark", "#0d1117"), ("light", "#ffffff")):
            text = (Path(self.root) / "a" / f"tdlib-compat-{theme}.svg").read_text(encoding="utf-8")
            doc = xml.dom.minidom.parseString(text)
            self.assertEqual(doc.documentElement.tagName, "svg")
            self.assertIn(bg, text)
            self.assertIn('id="skip-hatch"', text)
            # Labels with markup characters are escaped, not dropped.
            labels = [n.firstChild.data for n in doc.getElementsByTagName("text") if n.firstChild and n.firstChild.nodeType == n.TEXT_NODE]
            flat_text = " ".join(
                c.data
                for elem in doc.getElementsByTagName("text")
                for n in [elem, *elem.getElementsByTagName("tspan")]
                for c in n.childNodes
                if c.nodeType == c.TEXT_NODE
            )
            self.assertIn('Messages & "chats"', labels)
            self.assertIn("TON & <Wallet> (1)", flat_text)
            self.assertIn("TDLib 9.9.9 · MTProto Layer 301", flat_text)
            self.assertIn("50.0% of desktop-applicable methods", flat_text)
            self.assertIn("Supported", flat_text)
            self.assertIn("Skipped / N/A on desktop", flat_text)
            self.assertIn("Remaining", flat_text)


class RealRepoTests(unittest.TestCase):
    """The checked-in manifest against the checked-in schema."""

    def setUp(self):
        self.manifest = tc.load_manifest((REPO / tc.MANIFEST).read_text(encoding="utf-8"))
        self.schema = tc.parse_schema((REPO / tc.SCHEMA).read_text(encoding="utf-8"))
        self.words = tc.parse_policy_words((REPO / tc.POLICY).read_text(encoding="utf-8"))

    def test_every_name_lands_in_one_known_bucket(self):
        domains = {d["id"] for d in self.manifest["domains"]}
        excluded = {b["id"] for b in self.manifest["excluded"]}
        entries = self.schema["functions"] + [c for c in self.schema["constructors"] if tc.is_update(c)]
        for e in entries:
            where, bucket = tc.classify(e, self.manifest, self.words)
            self.assertIn(bucket, domains if where == "domain" else excluded, e["name"])

    def test_unknown_rule_fails(self):
        bad = dict(MANIFEST, excluded=[{"id": "x", "label": "X", "rule": "none", "reason": "r"}])
        with self.assertRaises(ValueError):
            tc.load_manifest(json.dumps(bad))

    def test_known_names(self):
        def where(name):
            entry = next(e for e in self.schema["functions"] if e["name"] == name)
            return tc.classify(entry, self.manifest, self.words)

        self.assertEqual(where("getTonWalletStakingInfo"), ("excluded", "ton-wallet"))
        self.assertEqual(where("answerInlineQuery"), ("excluded", "bot-only"))
        self.assertEqual(where("testCallEmpty"), ("excluded", "tdlib-testing"))
        self.assertEqual(where("sendMessage"), ("domain", "messaging"))
        self.assertEqual(where("getNewsfeed"), ("domain", "newsfeed"))
        self.assertEqual(where("getCallbackQueryAnswer"), ("domain", "bots-widgets"))
        self.assertEqual(where("getCommunityBannedMembers"), ("domain", "communities-folders"))
        self.assertEqual(where("getCallPacketRecoveryModel"), ("domain", "calls"))

    def test_previous_names_file_matches_its_version(self):
        meta, names = tc.parse_previous_names((REPO / tc.PREVIOUS_NAMES).read_text(encoding="utf-8"))
        pins = tc.parse_pins((REPO / tc.PINS).read_text(encoding="utf-8"))
        self.assertNotEqual(meta["version"], pins["version"])
        self.assertGreater(len(names["functions"]), 1000)

    def test_real_repo_check_and_used_beats_skipped(self):
        report = tc.check(REPO)
        s = report["summary"]
        self.assertGreater(s["desktop_percent"], s["methods_percent"])
        self.assertGreater(s["skipped_methods"], 100)
        self.assertEqual(s["methods_used"] + s["skipped_methods"] + s["remaining_methods"], s["client_methods"])
        self.assertEqual(s["desktop_methods"], s["methods_used"] + s["remaining_methods"])
        # Real synchronous methods used in src/ must never move to skipped.
        all_skipped_methods = {
            name
            for d in report["domains"]
            for grp in d["skipped"]
            for name in grp["methods"]
        }
        for used_sync in ("getTextEntities", "parseTextEntities", "getOption", "setLogStream"):
            self.assertNotIn(used_sync, all_skipped_methods)


if __name__ == "__main__":
    unittest.main()
