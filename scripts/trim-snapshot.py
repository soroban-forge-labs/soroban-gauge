#!/usr/bin/env python3
"""Shrink a `stellar snapshot create` file to what a gauge.toml needs.

A snapshot of a token or a lending pool holds one storage entry per holder
(balances, allowances, positions), often tens of thousands. Scenarios only
touch a few of them. This keeps every entry that is not keyed by an account
(configuration, reserves, instances, code) and, of the per-account entries,
only those for the addresses you list.

    scripts/trim-snapshot.py snapshot.json -o trimmed.json --keep C... --keep G...

An entry counts as per-account when its key is a vector whose second element
is an address, like `["Balance", address]`, or a map containing one. Keys
that name a contract which is itself in the snapshot (a pool's
`["ResData", asset]`) are always kept.
"""

import argparse
import json
import sys


def account_of(key):
    if not isinstance(key, dict) or "vec" not in key:
        return None
    for item in key["vec"][1:]:
        if isinstance(item, dict):
            if "address" in item:
                return item["address"]
            for pair in item.get("map", []):
                if isinstance(pair.get("val"), dict) and "address" in pair["val"]:
                    return pair["val"]["address"]
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("snapshot")
    parser.add_argument("-o", "--out", required=True)
    parser.add_argument("--keep", action="append", default=[], help="address whose per-account entries to keep (repeatable)")
    args = parser.parse_args()

    with open(args.snapshot, encoding="utf-8") as f:
        snap = json.load(f)
    keep = set(args.keep)
    # Contracts captured in the snapshot: keys naming them are configuration
    # (reserves, oracles), not holders.
    for entry in snap["ledger_entries"]:
        data = entry["entry"]["data"].get("contract_data")
        if data is not None and data["key"] == "ledger_key_contract_instance":
            keep.add(data["contract"])
    before = len(snap["ledger_entries"])
    kept = []
    for entry in snap["ledger_entries"]:
        data = entry["entry"]["data"].get("contract_data")
        if data is not None:
            owner = account_of(data["key"])
            if owner is not None and owner not in keep:
                continue
        kept.append(entry)
    snap["ledger_entries"] = kept
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(snap, f, separators=(",", ":"))
        f.write("\n")
    print(f"kept {len(kept)} of {before} entries", file=sys.stderr)


if __name__ == "__main__":
    main()
