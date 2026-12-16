#!/usr/bin/env python3
"""Measure how much of TDLib's client API Quill uses, from the code.

Reads the pins (src/pins.rs), the vendored schema (schema/td_api.tl), the
schema names of the TDLib before it (schema/td_api.previous-names.txt), the
agent policy's TON wallet words (src/agent/tools/td_policy.rs), the domain
map (scripts/tdlib-compat-domains.json) and every non-test Rust file under
src/. Writes tdlib-compat.json and two SVG cards, one for GitHub's dark theme
and one for its light theme.

What counts:
  * A method is used when some non-test, non-demo source builds a request
    with it: `"@type": "<method>"`.
  * An update is handled when its name appears as a string in such a file
    (the envelope parsers match on it).
  * Methods and updates in an excluded bucket (the TON wallet, bot-only API,
    TDLib's self-tests) are counted on their own and never in the totals.
  * Unused domain methods and updates matching a skipped rule (official-only,
    native Rust helpers, mobile-only, ads telemetry, Passport, creator studio)
    are tracked separately as skipped/N/A on desktop; anything used in src/
    always counts as supported.

Nothing here is typed in by hand: change the code or the schema and the
numbers follow. Standard library only.

Usage:
  scripts/tdlib_compat.py generate [--root DIR] [--out-dir DIR] [--generated-at ISO]
  scripts/tdlib_compat.py check [--root DIR]
  scripts/tdlib_compat.py snapshot-names --schema PATH --version V --commit SHA
"""
import argparse
import datetime
import hashlib
import json
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from xml.sax.saxutils import escape

SCHEMA_VERSION = 1
MANIFEST = "scripts/tdlib-compat-domains.json"
SCHEMA = "schema/td_api.tl"
PREVIOUS_NAMES = "schema/td_api.previous-names.txt"
PINS = "src/pins.rs"
POLICY = "src/agent/tools/td_policy.rs"
SCAN_ROOT = "src"
# Files that list TDLib names as data (pins, policy tables): naming a method
# there is not calling it.
NAME_LISTS = {PINS, POLICY}
PAGE = "https://shinycake.github.io/quill/#compatibility"
RECENT_LIMIT = 40


# ---------------------------------------------------------------- parsing


def parse_pins(text):
    """The TDLib version, commit and MTProto layer pinned in src/pins.rs."""

    def const(name, kind):
        pattern = rf'pub const {name}: &str =\s*"([^"]+)";' if kind == "str" else rf"pub const {name}: u32 = ([0-9_]+);"
        m = re.search(pattern, text)
        if not m:
            raise ValueError(f"{name} not found in {PINS}")
        return m.group(1) if kind == "str" else int(m.group(1).replace("_", ""))

    return {
        "version": const("TDLIB_CMAKE_VERSION", "str"),
        "commit": const("TDLIB_GIT_COMMIT", "str"),
        "mtproto_layer": const("TDLIB_MTPROTO_LAYER", "u32"),
        "schema_sha256": const("TD_API_TL_SHA256", "str"),
    }


_ENTRY = re.compile(r"^([a-z][A-Za-z0-9]*)(?:\s[^=]*)?=\s*([A-Za-z][A-Za-z0-9<>.]*)\s*;\s*$")


def _description(doc_lines):
    doc = " ".join(line.lstrip("/").lstrip("-") for line in doc_lines)
    m = re.search(r"@description\s(.*?)(?=\s@[a-z_]+\s|$)", doc)
    return m.group(1).strip() if m else ""


def parse_schema(text):
    """Constructors and functions of a td_api.tl, each with its description.

    Returns {"constructors": [...], "functions": [...]}, each entry a dict with
    name, result and description, in schema order. `//@class` lines and the
    built-in vector/double/string lines above the first description are kept
    out by the pattern (they have no lowercase-name = Type; shape or no doc).
    """
    if "---functions---" not in text:
        raise ValueError("td_api.tl has no ---functions--- line")
    out = {"constructors": [], "functions": []}
    section = "constructors"
    doc = []
    for line in text.splitlines():
        if line.startswith("---functions---"):
            section = "functions"
            doc = []
            continue
        if line.startswith("//"):
            if line.startswith("//@class"):
                continue
            doc.append(line)
            continue
        if not line.strip():
            continue
        m = _ENTRY.match(line)
        if m and doc:
            out[section].append({"name": m.group(1), "result": m.group(2), "description": _description(doc)})
        doc = []
    return out


def is_update(entry):
    return re.match(r"update[A-Z]", entry["name"]) is not None and entry["result"] == "Update"


def parse_previous_names(text):
    """schema/td_api.previous-names.txt: a header and `f name` / `c name` lines."""
    meta = {}
    names = {"functions": set(), "constructors": set()}
    for line in text.splitlines():
        if line.startswith("# "):
            key, _, value = line[2:].partition(": ")
            meta[key.strip()] = value.strip()
        elif line.startswith("f "):
            names["functions"].add(line[2:].strip())
        elif line.startswith("c "):
            names["constructors"].add(line[2:].strip())
    return meta, names


def snapshot_names(schema, version, commit):
    lines = [f"# version: {version}", f"# commit: {commit}"]
    lines += [f"c {e['name']}" for e in schema["constructors"]]
    lines += [f"f {e['name']}" for e in schema["functions"]]
    return "\n".join(lines) + "\n"


def parse_policy_words(text):
    """The TON_WALLET word list in src/agent/tools/td_policy.rs."""
    m = re.search(r"const TON_WALLET: &\[&str\] = &\[(.*?)\];", text, re.S)
    if not m:
        raise ValueError(f"TON_WALLET not found in {POLICY}")
    body = "\n".join(line.split("//", 1)[0] for line in m.group(1).splitlines())
    words = re.findall(r'"([^"]+)"', body)
    if not words:
        raise ValueError("TON_WALLET is empty")
    return words


# ---------------------------------------------------------------- scanning


def is_scanned(rel):
    """Non-test, non-demo Rust under src/, minus the files that list names as data."""
    if not rel.endswith(".rs") or rel in NAME_LISTS:
        return False
    parts = rel.split("/")
    name = parts[-1]
    if "tests" in parts[:-1] or name == "tests.rs" or name.startswith("tests_"):
        return False
    if name.endswith("_tests.rs") or "_tests_" in name:
        return False
    return not any("demo" in part for part in parts)


_CFG_TEST = re.compile(r"^#\[cfg\(test\)\]\s*\n\s*(?:pub(?:\([^)]*\))?\s+)?mod\s", re.M)
_REQUEST = re.compile(r'"@type"\s*:\s*"([a-z][A-Za-z0-9]*)"')
_REQUEST_IF = re.compile(r'"@type"\s*:\s*if\b[^{]*\{\s*"([a-z][A-Za-z0-9]*)"\s*\}\s*else\s*\{\s*"([a-z][A-Za-z0-9]*)"\s*\}')
_STRING = re.compile(r'"([a-z][A-Za-z0-9]*)"')


def strip_source(text):
    """Drop the #[cfg(test)] module at the end and whole-line comments."""
    m = _CFG_TEST.search(text)
    if m:
        text = text[: m.start()]
    return "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("//"))


def scan_source(text):
    """(request names, string literals) in one file's code."""
    code = strip_source(text)
    requests = set(_REQUEST.findall(code))
    for a, b in _REQUEST_IF.findall(code):
        requests.update((a, b))
    return requests, set(_STRING.findall(code))


def scan_tree(root):
    requests, strings, files = set(), set(), 0
    base = Path(root)
    for path in sorted((base / SCAN_ROOT).rglob("*.rs")):
        rel = path.relative_to(base).as_posix()
        if not is_scanned(rel):
            continue
        files += 1
        r, s = scan_source(path.read_text(encoding="utf-8", errors="replace"))
        requests |= r
        strings |= s
    return {"requests": requests, "strings": strings, "files": files}


# ---------------------------------------------------------------- classifying


_SKIPPED_RULE_KEYS = {"descriptions", "descriptions_ci", "patterns", "names"}


def load_manifest(text):
    manifest = json.loads(text)
    ids = [d["id"] for d in manifest["domains"]]
    if len(ids) != len(set(ids)):
        raise ValueError("duplicate domain id in manifest")
    if manifest["fallback"] not in ids:
        raise ValueError("fallback domain is not in the manifest")
    if sorted(manifest["display"]) != sorted(ids):
        raise ValueError("display must list every domain once")
    for b in manifest["excluded"]:
        if b["rule"] != "policy-words" and not b["rule"].startswith("description:"):
            raise ValueError(f"excluded bucket {b['id']}: unknown rule {b['rule']!r}")
    for d in manifest["domains"]:
        d["_patterns"] = [re.compile(p) for p in d["match"]]

    skipped = manifest.get("skipped", [])
    skip_ids = [s["id"] for s in skipped]
    if len(skip_ids) != len(set(skip_ids)):
        raise ValueError("duplicate skipped category id in manifest")
    seen_names = {}
    for s in skipped:
        rules = s.get("rules")
        if not isinstance(rules, dict) or not rules:
            raise ValueError(f"skipped category {s['id']}: rules must be a non-empty object")
        unknown = set(rules) - _SKIPPED_RULE_KEYS
        if unknown:
            raise ValueError(f"skipped category {s['id']}: unknown rule keys {sorted(unknown)}")
        if not any(rules.get(k) for k in _SKIPPED_RULE_KEYS):
            raise ValueError(f"skipped category {s['id']}: rules must define at least one matcher")
        names = rules.get("names", [])
        for name in names:
            if name in seen_names:
                raise ValueError(
                    f"skipped name {name!r} appears in both {seen_names[name]!r} and {s['id']!r}"
                )
            seen_names[name] = s["id"]
        s["_name_set"] = set(names)
        s["_patterns"] = [re.compile(p) for p in rules.get("patterns", [])]
        s["_desc"] = list(rules.get("descriptions", []))
        s["_desc_ci"] = [sub.lower() for sub in rules.get("descriptions_ci", [])]
    return manifest


def excluded_bucket(entry, manifest, ton_words):
    for bucket in manifest["excluded"]:
        rule = bucket["rule"]
        if rule == "policy-words" and any(w in entry["name"] for w in ton_words):
            return bucket["id"]
        if rule.startswith("description:") and rule[len("description:"):] in entry["description"]:
            return bucket["id"]
    return None


def skipped_category(entry, manifest):
    """Matched skipped category ID for an entry, with exact names taking precedence."""
    skipped = manifest.get("skipped", [])
    name = entry["name"]
    for cat in skipped:
        if name in cat["_name_set"]:
            return cat["id"]
    desc = entry["description"]
    desc_low = desc.lower()
    for cat in skipped:
        if any(sub in desc_low for sub in cat["_desc_ci"]):
            return cat["id"]
        if any(sub in desc for sub in cat["_desc"]):
            return cat["id"]
        if any(p.search(name) for p in cat["_patterns"]):
            return cat["id"]
    return None


def domain_of(name, manifest):
    for d in manifest["domains"]:
        if any(p.search(name) for p in d["_patterns"]):
            return d["id"]
    return manifest["fallback"]


def classify(entry, manifest, ton_words):
    """("excluded", bucket id) or ("domain", domain id) for a method or update."""
    bucket = excluded_bucket(entry, manifest, ton_words)
    if bucket:
        return "excluded", bucket
    return "domain", domain_of(entry["name"], manifest)


def evidence_holds(highlight, root, requests):
    for method in highlight.get("methods", []):
        if method not in requests:
            return False
    if "file" in highlight:
        path = Path(root) / highlight["file"]
        if not path.is_file():
            return False
        if not re.search(highlight["pattern"], path.read_text(encoding="utf-8", errors="replace")):
            return False
    return True


def pct(part, whole):
    return round(100.0 * part / whole, 1) if whole else 0.0


def build_report(*, pins, schema, schema_bytes, previous, manifest, ton_words, scan, root, generated_at, source_commit):
    prev_meta, prev_names = previous
    methods = schema["functions"]
    updates = [c for c in schema["constructors"] if is_update(c)]
    prev_known = bool(prev_names["functions"])
    added_functions = {e["name"] for e in methods if prev_known and e["name"] not in prev_names["functions"]}
    added_constructors = {
        e["name"] for e in schema["constructors"] if prev_known and e["name"] not in prev_names["constructors"]
    }
    removed = sorted(
        (prev_names["functions"] - {e["name"] for e in methods})
        | (prev_names["constructors"] - {e["name"] for e in schema["constructors"]})
    )

    skip_specs = manifest.get("skipped", [])
    domains = {
        d["id"]: {
            "id": d["id"],
            "label": d["label"],
            "blurb": d["blurb"],
            "methods": {
                "total": 0, "used": 0, "skipped": 0, "remaining": 0,
                "applicable": 0, "percent": 0.0, "desktop_percent": 0.0,
            },
            "updates": {
                "total": 0, "handled": 0, "skipped": 0, "remaining": 0,
                "applicable": 0, "percent": 0.0, "desktop_percent": 0.0,
            },
            "highlights": [],
            "recent": [],
            "skipped": [],
            "gaps": {"unused_methods": [], "unhandled_updates": []},
            "provenance": {"patterns": d["match"] or ["(everything no other domain matches)"]},
        }
        for d in manifest["domains"]
    }
    domain_skipped = {
        d["id"]: {s["id"]: {"methods": [], "updates": []} for s in skip_specs}
        for d in manifest["domains"]
    }
    skipped_cats = {
        s["id"]: {
            "id": s["id"],
            "label": s["label"],
            "short_label": s.get("short_label", s["label"]),
            "reason": s["reason"],
            "methods": 0,
            "updates": 0,
            "examples": [],
        }
        for s in skip_specs
    }
    excluded = {
        b["id"]: {"id": b["id"], "label": b["label"], "reason": b["reason"], "rule": b["rule"], "methods": 0, "updates": 0, "examples": []}
        for b in manifest["excluded"]
    }

    for kind, entries in (("method", methods), ("update", updates)):
        for e in entries:
            where, bucket = classify(e, manifest, ton_words)
            if where == "excluded":
                ex = excluded[bucket]
                ex["methods" if kind == "method" else "updates"] += 1
                ex["examples"].append(e["name"])
                continue
            d = domains[bucket]
            if kind == "method":
                used = e["name"] in scan["requests"]
                d["methods"]["total"] += 1
                # Ironclad honesty rule: anything called in src/ is ALWAYS supported.
                skip_id = None if used else skipped_category(e, manifest)
                if used:
                    d["methods"]["used"] += 1
                elif skip_id:
                    d["methods"]["skipped"] += 1
                    domain_skipped[bucket][skip_id]["methods"].append(e["name"])
                    skipped_cats[skip_id]["methods"] += 1
                    skipped_cats[skip_id]["examples"].append(e["name"])
                else:
                    d["methods"]["remaining"] += 1
                    d["gaps"]["unused_methods"].append(e["name"])
                if e["name"] in added_functions:
                    rec = {"name": e["name"], "kind": "method", "used": used}
                    if skip_id:
                        rec["skipped"] = True
                    d["recent"].append(rec)
            else:
                handled = e["name"] in scan["strings"]
                d["updates"]["total"] += 1
                skip_id = None if handled else skipped_category(e, manifest)
                if handled:
                    d["updates"]["handled"] += 1
                elif skip_id:
                    d["updates"]["skipped"] += 1
                    domain_skipped[bucket][skip_id]["updates"].append(e["name"])
                    skipped_cats[skip_id]["updates"] += 1
                    skipped_cats[skip_id]["examples"].append(e["name"])
                else:
                    d["updates"]["remaining"] += 1
                    d["gaps"]["unhandled_updates"].append(e["name"])
                if e["name"] in added_constructors:
                    rec = {"name": e["name"], "kind": "update", "used": handled}
                    if skip_id:
                        rec["skipped"] = True
                    d["recent"].append(rec)

    unmatched = []
    for spec in manifest["domains"]:
        did = spec["id"]
        d = domains[did]
        m = d["methods"]
        u = d["updates"]
        m["applicable"] = m["used"] + m["remaining"]
        m["percent"] = pct(m["used"], m["total"])
        m["desktop_percent"] = pct(m["used"], m["applicable"])
        u["applicable"] = u["handled"] + u["remaining"]
        u["percent"] = pct(u["handled"], u["total"])
        u["desktop_percent"] = pct(u["handled"], u["applicable"])
        d["recent"] = sorted(d["recent"], key=lambda r: (not r["used"], r["name"]))[:RECENT_LIMIT]
        for s in skip_specs:
            bucket_items = domain_skipped[did][s["id"]]
            if bucket_items["methods"] or bucket_items["updates"]:
                d["skipped"].append({
                    "id": s["id"],
                    "label": s["label"],
                    "reason": s["reason"],
                    "methods": sorted(bucket_items["methods"]),
                    "updates": sorted(bucket_items["updates"]),
                })
        d["gaps"]["unused_methods"].sort()
        d["gaps"]["unhandled_updates"].sort()
        for h in spec.get("highlights", []):
            if evidence_holds(h, root, scan["requests"]):
                d["highlights"].append(h["text"])
            else:
                unmatched.append({"domain": did, "text": h["text"]})
    for ex in excluded.values():
        ex["count"] = ex["methods"] + ex["updates"]
        ex["examples"] = sorted(ex["examples"])[:12]
        del ex["rule"]
    for sc in skipped_cats.values():
        sc["count"] = sc["methods"] + sc["updates"]
        sc["examples"] = sorted(sc["examples"])[:12]

    order = manifest["display"]
    dlist = [domains[i] for i in order]
    client_methods = sum(d["methods"]["total"] for d in dlist)
    used_methods = sum(d["methods"]["used"] for d in dlist)
    skipped_methods = sum(d["methods"]["skipped"] for d in dlist)
    remaining_methods = sum(d["methods"]["remaining"] for d in dlist)
    desktop_methods = used_methods + remaining_methods
    client_updates = sum(d["updates"]["total"] for d in dlist)
    handled_updates = sum(d["updates"]["handled"] for d in dlist)
    skipped_updates = sum(d["updates"]["skipped"] for d in dlist)
    remaining_updates = sum(d["updates"]["remaining"] for d in dlist)
    desktop_updates = handled_updates + remaining_updates
    recent_used = sum(1 for d in dlist for r in d["recent"] if r["used"])

    return {
        "schema_version": SCHEMA_VERSION,
        "generated_at": generated_at,
        "source": {"repository": "shinycake/quill", "commit": source_commit},
        "tdlib": {
            "version": pins["version"],
            "commit": pins["commit"],
            "mtproto_layer": pins["mtproto_layer"],
            "schema_sha256": pins["schema_sha256"],
            "schema_bytes": schema_bytes,
        },
        "schema": {
            "constructors": len(schema["constructors"]),
            "functions": len(methods),
            "updates": len(updates),
        },
        "since_previous": {
            "version": prev_meta.get("version"),
            "commit": prev_meta.get("commit"),
            "added_methods": len(added_functions),
            "added_constructors": len(added_constructors),
            "removed": len(removed),
            "recent_used": recent_used,
        },
        "summary": {
            "client_methods": client_methods,
            "methods_used": used_methods,
            "methods_percent": pct(used_methods, client_methods),
            "skipped_methods": skipped_methods,
            "remaining_methods": remaining_methods,
            "desktop_methods": desktop_methods,
            "desktop_percent": pct(used_methods, desktop_methods),
            "client_updates": client_updates,
            "updates_handled": handled_updates,
            "updates_percent": pct(handled_updates, client_updates),
            "skipped_updates": skipped_updates,
            "remaining_updates": remaining_updates,
            "desktop_updates": desktop_updates,
            "desktop_updates_percent": pct(handled_updates, desktop_updates),
            "excluded_methods": sum(e["methods"] for e in excluded.values()),
            "excluded_updates": sum(e["updates"] for e in excluded.values()),
        },
        "domains": dlist,
        "skipped_categories": [skipped_cats[s["id"]] for s in skip_specs],
        "excluded": [excluded[b["id"]] for b in manifest["excluded"]],
        "provenance": {
            "pins": PINS,
            "schema": SCHEMA,
            "previous_names": PREVIOUS_NAMES,
            "policy": POLICY,
            "manifest": MANIFEST,
            "scanned": SCAN_ROOT + "/",
            "files_scanned": scan["files"],
            "method_rule": 'a non-test, non-demo file under src/ builds a request with "@type": "<method>"',
            "update_rule": "a non-test, non-demo file under src/ names the update as a string",
            "skipped": "tests (tests/, tests.rs, tests_*.rs, *_tests.rs, *_tests_*.rs, #[cfg(test)] modules), demos, comments, "
            + " and ".join(sorted(NAME_LISTS)),
            "unmatched_highlights": unmatched,
        },
    }


# ---------------------------------------------------------------- SVG

THEMES = {
    "dark": {
        "page": "#0d1117", "card": "#161b22", "border": "#30363d", "text": "#e6edf3",
        "muted": "#9198a1", "track": "#21262d", "bar": "#4493f8",
        "skip": "#3d4756", "skip_stripe": "#58667a", "dot": "#3fb950",
    },
    "light": {
        "page": "#ffffff", "card": "#f6f8fa", "border": "#d1d9e0", "text": "#1f2328",
        "muted": "#59636e", "track": "#e6ebf1", "bar": "#0969da",
        "skip": "#b8c4d1", "skip_stripe": "#8c9bab", "dot": "#1a7f37",
    },
}
FONT = "-apple-system, BlinkMacSystemFont, 'Segoe UI', 'Noto Sans', Helvetica, Arial, sans-serif"
WIDTH = 820


def _t(x, y, text, *, size=12, fill, weight=None, anchor=None, extra=""):
    attrs = f'x="{x}" y="{y}" font-size="{size}" fill="{fill}"'
    if weight:
        attrs += f' font-weight="{weight}"'
    if anchor:
        attrs += f' text-anchor="{anchor}"'
    return f"<text {attrs}{extra}>{escape(str(text))}</text>"


def _stacked_bar(clip_id, x, y, w, h, used, skipped, total, c):
    used_w = min(float(w), max(2.0, round(w * used / total, 1))) if (total and used > 0) else 0.0
    if total and skipped > 0:
        if used + skipped >= total:
            skip_w = round(max(0.0, w - used_w), 1)
        else:
            skip_w = min(round(max(0.0, w - used_w), 1), max(2.0, round(w * skipped / total, 1)))
    else:
        skip_w = 0.0
    parts = [f'<g clip-path="url(#{clip_id})">', f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{c["track"]}"/>']
    if used_w > 0:
        parts.append(f'<rect x="{x}" y="{y}" width="{used_w}" height="{h}" fill="{c["bar"]}"/>')
    if skip_w > 0:
        sx = round(x + used_w, 1)
        parts.append(f'<rect x="{sx}" y="{y}" width="{skip_w}" height="{h}" fill="url(#skip-hatch)"/>')
    parts.append("</g>")
    return parts


def render_svg(report, theme):
    c = THEMES[theme]
    t = report["tdlib"]
    s = report["summary"]
    domains = report["domains"]
    rows = (len(domains) + 1) // 2
    pad, gutter = 20, 24
    top, row_h = 120, 24
    foot = top + rows * row_h + 8
    skipped_items = [sc for sc in report.get("skipped_categories", []) if sc["count"] > 0]
    height = foot + (52 if skipped_items else 36)

    col_w = (WIDTH - 2 * pad - gutter) // 2
    label_w, bar_w = 192, 90
    overall_w = WIDTH - 2 * pad

    title = f"TDLib {t['version']} · MTProto Layer {t['mtproto_layer']}"
    headline = (
        f"{s['desktop_percent']}% of desktop-applicable methods · "
        f"{s['methods_used']:,} supported · {s['skipped_methods']:,} skipped/N/A · {s['remaining_methods']:,} remaining"
    )
    clips = [f'<clipPath id="bc-all"><rect x="{pad}" y="68" width="{overall_w}" height="9" rx="4.5"/></clipPath>']
    for i in range(len(domains)):
        col, row = divmod(i, rows)
        bx = pad + col * (col_w + gutter) + label_w
        by = top + row * row_h + 6
        clips.append(f'<clipPath id="bc-{i}"><rect x="{bx}" y="{by}" width="{bar_w}" height="7" rx="3.5"/></clipPath>')

    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" viewBox="0 0 {WIDTH} {height}" role="img" aria-labelledby="t d">',
        f'<title id="t">Quill TDLib compatibility: {escape(title)}</title>',
        f'<desc id="d">{escape(headline)}. Measured from Quill\'s source code against the pinned TDLib schema.</desc>',
        "<defs>",
        f'<pattern id="skip-hatch" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">'
        f'<rect width="6" height="6" fill="{c["skip"]}"/>'
        f'<line x1="0" y1="0" x2="0" y2="6" stroke="{c["skip_stripe"]}" stroke-width="2"/></pattern>',
        *clips,
        "</defs>",
        f'<rect width="{WIDTH}" height="{height}" fill="{c["page"]}"/>',
        f'<rect x="0.5" y="0.5" width="{WIDTH - 1}" height="{height - 1}" rx="10" fill="{c["card"]}" stroke="{c["border"]}"/>',
        f'<g font-family="{escape(FONT, {chr(39): "&apos;"})}">',
        f'<circle cx="{pad + 5}" cy="27" r="4.5" fill="{c["dot"]}"/>',
        _t(pad + 17, 32, title, size=15, fill=c["text"], weight="600"),
        _t(WIDTH - pad, 32, "Quill · TDLib compatibility", size=12, fill=c["muted"], anchor="end"),
        f'<text x="{pad}" y="56" font-size="13" font-variant-numeric="tabular-nums">'
        f'<tspan font-weight="700" fill="{c["text"]}">{escape(str(s["desktop_percent"]))}% of desktop-applicable methods</tspan>'
        f'<tspan fill="{c["muted"]}"> · {s["methods_used"]:,} supported · {s["skipped_methods"]:,} skipped/N/A · {s["remaining_methods"]:,} remaining</tspan>'
        f"</text>",
        *_stacked_bar("bc-all", pad, 68, overall_w, 9, s["methods_used"], s["skipped_methods"], s["client_methods"], c),
        f'<rect x="{pad}" y="85" width="10" height="10" rx="2.5" fill="{c["bar"]}"/>',
        _t(pad + 14, 94, "Supported", size=11, fill=c["muted"]),
        f'<rect x="{pad + 92}" y="85" width="10" height="10" rx="2.5" fill="url(#skip-hatch)" stroke="{c["border"]}" stroke-width="0.6"/>',
        _t(pad + 106, 94, "Skipped / N/A on desktop", size=11, fill=c["muted"]),
        f'<rect x="{pad + 274}" y="85" width="10" height="10" rx="2.5" fill="{c["track"]}" stroke="{c["border"]}" stroke-width="0.6"/>',
        _t(pad + 288, 94, "Remaining", size=11, fill=c["muted"]),
        f'<text x="{WIDTH - pad}" y="94" font-size="11.5" text-anchor="end" font-variant-numeric="tabular-nums">'
        f'<tspan font-weight="600" fill="{c["text"]}">{escape(str(s["desktop_updates_percent"]))}%</tspan>'
        f'<tspan fill="{c["muted"]}"> of desktop updates ({s["updates_handled"]}/{s["desktop_updates"]})</tspan>'
        f"</text>",
        f'<line x1="{pad}" y1="108" x2="{WIDTH - pad}" y2="108" stroke="{c["border"]}" stroke-opacity="0.7"/>',
    ]
    for i, d in enumerate(domains):
        col, row = divmod(i, rows)
        x = pad + col * (col_w + gutter)
        y = top + row * row_h
        m = d["methods"]
        bx = x + label_w
        pct_text = f"{round(m['desktop_percent'])}%" if m["applicable"] else "–"
        out += [
            _t(x, y + 13, d["label"], size=11.5, fill=c["text"]),
            *_stacked_bar(f"bc-{i}", bx, y + 6, bar_w, 7, m["used"], m["skipped"], m["total"], c),
            _t(
                x + col_w - 38, y + 13, f"{m['used']}/{m['applicable']}",
                size=11, fill=c["muted"], anchor="end", extra=' font-variant-numeric="tabular-nums"',
            ),
            _t(
                x + col_w, y + 13, pct_text,
                size=11.5, fill=c["text"], weight="600", anchor="end", extra=' font-variant-numeric="tabular-nums"',
            ),
        ]

    ex_text = "Excluded by design: " + ", ".join(f"{e['label']} ({e['count']})" for e in report["excluded"])
    commit = (report["source"]["commit"] or "")[:7]
    out += [
        f'<line x1="{pad}" y1="{foot}" x2="{WIDTH - pad}" y2="{foot}" stroke="{c["border"]}"/>',
        _t(pad, foot + 20, ex_text, size=11, fill=c["muted"]),
        _t(WIDTH - pad, foot + 20, f"from src/ at {commit}" if commit else "from src/", size=11, fill=c["muted"], anchor="end"),
    ]
    if skipped_items:
        sk_text = "Skipped / N/A: " + ", ".join(
            f"{sc.get('short_label', sc['label'])} ({sc['count']})" for sc in skipped_items
        )
        out.append(_t(pad, foot + 37, sk_text, size=11, fill=c["muted"]))
    out += ["</g>", "</svg>"]
    return "\n".join(out) + "\n"


# ---------------------------------------------------------------- validation


def validate_report(report, schema, manifest, ton_words):
    """Verify report invariants, schema coverage of explicit skipped rules, and disjointness."""
    schema_entries = {e["name"]: e for e in schema["functions"]}
    schema_entries.update({c["name"]: c for c in schema["constructors"] if is_update(c)})
    for spec in manifest.get("skipped", []):
        for name in spec.get("rules", {}).get("names", []):
            if name not in schema_entries:
                raise ValueError(f"skipped category {spec['id']}: {name!r} is not a schema method or update")
            where, bucket = classify(schema_entries[name], manifest, ton_words)
            if where == "excluded":
                raise ValueError(
                    f"skipped category {spec['id']}: {name!r} is already excluded ({bucket})"
                )

    for d in report["domains"]:
        m, u = d["methods"], d["updates"]
        if m["used"] + m["skipped"] + m["remaining"] != m["total"]:
            raise ValueError(f"{d['id']}: methods do not sum to total")
        if m["applicable"] != m["used"] + m["remaining"]:
            raise ValueError(f"{d['id']}: applicable methods mismatch")
        if len(d["gaps"]["unused_methods"]) != m["remaining"]:
            raise ValueError(f"{d['id']}: unused_methods length mismatch")
        skip_m = [name for s in d["skipped"] for name in s["methods"]]
        if len(skip_m) != m["skipped"] or len(set(skip_m)) != len(skip_m):
            raise ValueError(f"{d['id']}: skipped methods count or uniqueness mismatch")
        if set(skip_m) & set(d["gaps"]["unused_methods"]):
            raise ValueError(f"{d['id']}: overlap between skipped and gap methods")

        if u["handled"] + u["skipped"] + u["remaining"] != u["total"]:
            raise ValueError(f"{d['id']}: updates do not sum to total")
        if u["applicable"] != u["handled"] + u["remaining"]:
            raise ValueError(f"{d['id']}: applicable updates mismatch")
        if len(d["gaps"]["unhandled_updates"]) != u["remaining"]:
            raise ValueError(f"{d['id']}: unhandled_updates length mismatch")
        skip_u = [name for s in d["skipped"] for name in s["updates"]]
        if len(skip_u) != u["skipped"] or len(set(skip_u)) != len(skip_u):
            raise ValueError(f"{d['id']}: skipped updates count or uniqueness mismatch")
        if set(skip_u) & set(d["gaps"]["unhandled_updates"]):
            raise ValueError(f"{d['id']}: overlap between skipped and gap updates")

    s = report["summary"]
    if s["client_methods"] + s["excluded_methods"] != report["schema"]["functions"]:
        raise ValueError("summary method counts do not match schema functions")
    if s["client_updates"] + s["excluded_updates"] != report["schema"]["updates"]:
        raise ValueError("summary update counts do not match schema updates")
    if s["methods_used"] + s["skipped_methods"] + s["remaining_methods"] != s["client_methods"]:
        raise ValueError("summary method buckets do not sum to client_methods")
    if s["desktop_methods"] != s["methods_used"] + s["remaining_methods"]:
        raise ValueError("summary desktop_methods mismatch")
    if s["updates_handled"] + s["skipped_updates"] + s["remaining_updates"] != s["client_updates"]:
        raise ValueError("summary update buckets do not sum to client_updates")
    if s["desktop_updates"] != s["updates_handled"] + s["remaining_updates"]:
        raise ValueError("summary desktop_updates mismatch")
    if sum(sc["methods"] for sc in report["skipped_categories"]) != s["skipped_methods"]:
        raise ValueError("skipped_categories methods sum mismatch")
    if sum(sc["updates"] for sc in report["skipped_categories"]) != s["skipped_updates"]:
        raise ValueError("skipped_categories updates sum mismatch")


# ---------------------------------------------------------------- CLI


def git(root, *args):
    try:
        res = subprocess.run(["git", "-C", str(root), *args], capture_output=True, text=True, check=False)
    except OSError:
        return None
    return res.stdout.strip() or None if res.returncode == 0 else None


def _compute_report(root, generated_at=None):
    root = Path(root)
    schema_raw = (root / SCHEMA).read_bytes()
    schema = parse_schema(schema_raw.decode("utf-8"))
    pins = parse_pins((root / PINS).read_text(encoding="utf-8"))
    prev_path = root / PREVIOUS_NAMES
    previous = parse_previous_names(prev_path.read_text(encoding="utf-8")) if prev_path.is_file() else ({}, {"functions": set(), "constructors": set()})
    manifest = load_manifest((root / MANIFEST).read_text(encoding="utf-8"))
    ton_words = parse_policy_words((root / POLICY).read_text(encoding="utf-8"))
    if hashlib.sha256(schema_raw).hexdigest() != pins["schema_sha256"]:
        raise ValueError(f"{SCHEMA} does not match TD_API_TL_SHA256 in {PINS}")
    source_commit = os.environ.get("GITHUB_SHA") or git(root, "rev-parse", "HEAD")
    if generated_at is None:
        epoch = os.environ.get("SOURCE_DATE_EPOCH")
        if epoch:
            generated_at = datetime.datetime.fromtimestamp(int(epoch), datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        else:
            generated_at = git(root, "log", "-1", "--format=%cd", "--date=format-local:%Y-%m-%dT%H:%M:%SZ")
    report = build_report(
        pins=pins,
        schema=schema,
        schema_bytes=len(schema_raw),
        previous=previous,
        manifest=manifest,
        ton_words=ton_words,
        scan=scan_tree(root),
        root=root,
        generated_at=generated_at,
        source_commit=source_commit,
    )
    return report, schema, manifest, ton_words


def generate(root, out_dir, generated_at=None):
    report, _, _, _ = _compute_report(root, generated_at)
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    (out / "tdlib-compat.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    for theme in THEMES:
        (out / f"tdlib-compat-{theme}.svg").write_text(render_svg(report, theme), encoding="utf-8")
    return report


def check(root):
    report, schema, manifest, ton_words = _compute_report(root)
    validate_report(report, schema, manifest, ton_words)
    for theme in THEMES:
        svg = render_svg(report, theme)
        elem = ET.fromstring(svg)
        if not elem.tag.endswith("svg"):
            raise ValueError(f"unexpected root SVG element for {theme}: {elem.tag}")
    return report


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    default_root = str(Path(__file__).resolve().parent.parent)
    g = sub.add_parser("generate", help="write tdlib-compat.json and the SVG cards")
    g.add_argument("--root", default=default_root)
    g.add_argument("--out-dir", default="site/data")
    g.add_argument("--generated-at", help="ISO time to stamp (default: SOURCE_DATE_EPOCH, else the HEAD commit time)")
    c = sub.add_parser("check", help="validate manifest, invariants, and SVG output without writing")
    c.add_argument("--root", default=default_root)
    s = sub.add_parser("snapshot-names", help="print the names in a td_api.tl, for schema/td_api.previous-names.txt")
    s.add_argument("--schema", required=True)
    s.add_argument("--version", required=True)
    s.add_argument("--commit", required=True)
    args = ap.parse_args(argv)
    if args.cmd == "snapshot-names":
        schema = parse_schema(Path(args.schema).read_text(encoding="utf-8"))
        sys.stdout.write(snapshot_names(schema, args.version, args.commit))
        return 0
    if args.cmd == "check":
        report = check(args.root)
        s = report["summary"]
        print(
            f"tdlib-compat check: OK ({s['methods_used']}/{s['desktop_methods']} desktop methods "
            f"[{s['desktop_percent']}%], {s['skipped_methods']} skipped, {s['remaining_methods']} remaining; "
            f"{s['updates_handled']}/{s['desktop_updates']} desktop updates [{s['desktop_updates_percent']}%])"
        )
        return 0
    report = generate(args.root, args.out_dir, args.generated_at)
    s = report["summary"]
    print(
        f"tdlib-compat: TDLib {report['tdlib']['version']} layer {report['tdlib']['mtproto_layer']}: "
        f"{s['methods_used']}/{s['desktop_methods']} desktop methods ({s['desktop_percent']}%, "
        f"{s['skipped_methods']} skipped/N/A, {s['remaining_methods']} remaining; "
        f"{s['methods_used']}/{s['client_methods']} raw [{s['methods_percent']}%]), "
        f"{s['updates_handled']}/{s['desktop_updates']} desktop updates ({s['desktop_updates_percent']}%), "
        f"{s['excluded_methods']} methods and {s['excluded_updates']} updates excluded by design"
    )
    for h in report["provenance"]["unmatched_highlights"]:
        print(f"tdlib-compat: highlight not shown, evidence missing: [{h['domain']}] {h['text']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
