#!/usr/bin/env python3
"""Generate typed protocol-47 packets from PrismarineJS/minecraft-data.

Usage:
    python tools/gen_packets.py path/to/protocol.json src/packets/mod.rs

The schema is MIT-licensed factual protocol data. The output is original Rust
code: structs for every packet and nested container, codecs, packet enums and
round-trip tests. Run `cargo fmt -p rc-proto` after regenerating.
"""
from __future__ import annotations

import json
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

RUST_KEYWORDS = {
    "as", "break", "const", "continue", "crate", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
    "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
    "super", "trait", "true", "type", "unsafe", "use", "where", "while",
    "async", "await", "dyn", "abstract", "become", "box", "do", "final",
    "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try",
}

PRIMITIVES = {
    "varint": "i32",
    "varlong": "i64",
    "u8": "u8",
    "i8": "i8",
    "u16": "u16",
    "i16": "i16",
    "i32": "i32",
    "i64": "i64",
    "bool": "bool",
    "f32": "f32",
    "f64": "f64",
    "UUID": "Uuid",
    "string": "String",
    "ByteArray": "Vec<u8>",
    "position": "BlockPos",
    "slot": "Slot",
    "vec3i16": "Vec3i16",
    "entityMetadata": "Metadata",
    "restBuffer": "Vec<u8>",
    "nbt": "Vec<u8>",
    "optionalNbt": "Option<Vec<u8>>",
    "pstring": "String",
}

DIRECTIONS = [
    ("handshaking", "serverbound", "toServer"),
    ("status", "clientbound", "toClient"),
    ("status", "serverbound", "toServer"),
    ("login", "clientbound", "toClient"),
    ("login", "serverbound", "toServer"),
    ("play", "clientbound", "toClient"),
    ("play", "serverbound", "toServer"),
]


def snake(name: str) -> str:
    s1 = re.sub(r"(.)([A-Z][a-z]+)", r"\1_\2", name)
    s2 = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", s1).lower()
    s2 = s2.replace("-", "_").replace(" ", "_")
    if s2 in RUST_KEYWORDS:
        s2 += "_"
    return s2


def camel(name: str) -> str:
    return "".join(part[:1].upper() + part[1:] for part in name.split("_") if part)


def rust_str(value: str) -> str:
    return json.dumps(value)


def key_int(key: str) -> int:
    return int(key, 0)


@dataclass
class StructDef:
    name: str
    fields: list["FieldDef"] = field(default_factory=list)
    compare_fields: dict[str, list["FieldDef"]] = field(default_factory=dict)


@dataclass
class FieldDef:
    orig: str
    rust: str
    node: Any
    hint: str
    rust_type: str = ""
    info: dict[str, Any] = field(default_factory=dict)


@dataclass
class PacketDef:
    state: str
    direction: str
    id: int
    wire_name: str
    variant: str
    struct: str
    body: Any = None


class Generator:
    def __init__(self, schema: dict[str, Any]):
        self.schema = schema
        self.structs: dict[str, StructDef] = {}
        self.packets: dict[tuple[str, str], list[PacketDef]] = {}
        self.packet_structs: set[str] = set()

    # ------------------------------------------------------------------ types
    def resolve_struct(self, node: Any, name: str, top: bool = False) -> str:
        if name in self.structs:
            return name
        assert isinstance(node, list) and node[0] == "container", (name, node)
        sdef = StructDef(name)
        self.structs[name] = sdef
        for raw_field in node[1]:
            if raw_field.get("anon"):
                raise RuntimeError(f"unexpected anonymous field in {name}")
            orig = raw_field.get("name")
            assert isinstance(orig, str), (name, raw_field)
            rname = snake(orig)
            if any(f.rust == rname for f in sdef.fields):
                raise RuntimeError(f"duplicate Rust field {name}.{rname} from {orig}")
            fnode = raw_field["type"]
            base_hint = name + camel(rname)
            hint = base_hint + "Item" if self.is_array(fnode) else base_hint
            fdef = FieldDef(orig=orig, rust=rname, node=fnode, hint=hint)
            self.resolve_type(fdef, sdef)
            # Vanilla 1.8.9 S0EPacketSpawnObject writes the velocity only
            # when objectData > 0; mc-data models this as a switch with only
            # the "0" key, which misses negative objectData values.
            if (
                sdef.name == "SpawnEntity"
                and fdef.orig == "velocity"
                and fdef.info.get("kind") == "switch"
                and fdef.info.get("compare") == "objectData"
            ):
                fdef.info["gt_zero_switch"] = True
            sdef.fields.append(fdef)
        return name

    @staticmethod
    def is_array(node: Any) -> bool:
        return isinstance(node, list) and node[0] == "array"

    def resolve_type(self, fdef: FieldDef, sdef: StructDef) -> None:
        """Compute the Rust type and switch metadata for a field."""
        node = fdef.node
        hint = fdef.hint
        if isinstance(node, str):
            if node not in PRIMITIVES:
                raise RuntimeError(f"unknown primitive {node} in {sdef.name}.{fdef.orig}")
            fdef.rust_type = PRIMITIVES[node]
            fdef.info = {"kind": "primitive", "name": node}
            return
        kind = node[0]
        if kind == "container":
            name = self.resolve_struct(node, hint)
            fdef.rust_type = name
            fdef.info = {"kind": "struct", "name": name}
        elif kind == "array":
            cfg = node[1]
            elem = cfg["type"]
            elem_type = self.resolve_type_expr(elem, hint, fdef.orig)
            fdef.rust_type = f"Vec<{elem_type}>"
            fdef.info = {"kind": "array", "cfg": cfg, "elem_type": elem_type}
        elif kind == "buffer":
            cfg = node[1]
            fdef.rust_type = "Vec<u8>"
            fdef.info = {"kind": "buffer", "cfg": cfg}
        elif kind == "option":
            inner = node[1]
            inner_type = self.resolve_type_expr(inner, hint, fdef.orig)
            fdef.rust_type = f"Option<{inner_type}>"
            fdef.info = {"kind": "option", "inner": inner, "inner_type": inner_type}
        elif kind == "mapper":
            base = node[1]["type"]
            base_type = self.resolve_type_expr(base, hint, fdef.orig)
            fdef.rust_type = base_type
            fdef.info = {
                "kind": "mapper",
                "base": base,
                "mappings": node[1].get("mappings", {}),
            }
        elif kind == "switch":
            cfg = node[1]
            compare = cfg["compareTo"]
            if compare.startswith("..") or compare.startswith("$"):
                raise RuntimeError(f"unexpected relative switch in {sdef.name}.{fdef.orig}: {compare}")
            branches: dict[str, Any] = {}
            for key, bnode in cfg.get("fields", {}).items():
                branches[key] = bnode
            default = cfg.get("default")
            non_void_types: set[str] = set()
            key_types: dict[str, str] = {}
            for key, bnode in branches.items():
                btype = self.branch_type(bnode, hint + "Branch" + camel(snake(key)), fdef.orig)
                key_types[key] = btype
                if btype != "void":
                    non_void_types.add(btype)
            default_type = "void"
            if default is not None:
                default_type = self.branch_type(default, hint + "Default", fdef.orig)
                if default_type != "void":
                    non_void_types.add(default_type)
            if len(non_void_types) != 1:
                raise RuntimeError(
                    f"switch {sdef.name}.{fdef.orig} has mixed branch types {non_void_types}"
                )
            inner_type = next(iter(non_void_types))
            has_void_branch = any(t == "void" for t in key_types.values())
            always_present = default_type != "void" and not has_void_branch
            if always_present:
                fdef.rust_type = inner_type
            else:
                fdef.rust_type = f"Option<{inner_type}>"
            fdef.info = {
                "kind": "switch",
                "compare": compare,
                "cfg": cfg,
                "branch_nodes": branches,
                "key_types": key_types,
                "default_node": default,
                "default_type": default_type,
                "inner_type": inner_type,
                "always_present": always_present,
                "is_optional": not always_present,
            }
            sdef.compare_fields.setdefault(compare, []).append(fdef)
        else:
            raise RuntimeError(f"unsupported node kind {kind} at {sdef.name}.{fdef.orig}")

    def branch_type(self, node: Any, hint: str, ctx: str) -> str:
        if node == "void":
            return "void"
        return self.resolve_type_expr(node, hint, ctx)

    def resolve_type_expr(self, node: Any, hint: str, ctx: str) -> str:
        if isinstance(node, str):
            if node == "void":
                return "void"
            if node not in PRIMITIVES:
                raise RuntimeError(f"unknown primitive {node} in {ctx}")
            return PRIMITIVES[node]
        kind = node[0]
        if kind == "container":
            return self.resolve_struct(node, hint)
        if kind == "array":
            cfg = node[1]
            elem_type = self.resolve_type_expr(cfg["type"], hint + "Item", ctx)
            return f"Vec<{elem_type}>"
        if kind == "buffer":
            return "Vec<u8>"
        if kind == "option":
            return f"Option<{self.resolve_type_expr(node[1], hint, ctx)}>"
        if kind == "mapper":
            return self.resolve_type_expr(node[1]["type"], hint, ctx)
        if kind == "switch":
            cfg = node[1]
            types = set()
            for key, bnode in cfg.get("fields", {}).items():
                t = self.branch_type(bnode, hint + camel(snake(key)), ctx)
                if t != "void":
                    types.add(t)
            if "default" in cfg:
                t = self.branch_type(cfg["default"], hint + "Default", ctx)
                if t != "void":
                    types.add(t)
            if len(types) != 1:
                raise RuntimeError(f"nested switch with mixed types in {ctx}: {types}")
            inner = next(iter(types))
            has_void = any(self.branch_type(n, hint, ctx) == "void" for n in cfg.get("fields", {}).values())
            always = "default" in cfg and self.branch_type(cfg["default"], hint, ctx) != "void" and not has_void
            return inner if always else f"Option<{inner}>"
        raise RuntimeError(f"unsupported type node {kind} in {ctx}")

    # ---------------------------------------------------------------- collect
    def collect(self) -> None:
        for state, direction, wire_dir in DIRECTIONS:
            key = (state, direction)
            self.packets[key] = []
            types = self.schema[state][wire_dir]["types"]
            if "packet" not in types:
                continue
            mapping = types["packet"][1][0]["type"][1]["mappings"]
            for id_hex, wire_name in mapping.items():
                body_name = "packet_" + wire_name
                body = types[body_name]
                assert isinstance(body, list) and body[0] == "container", body_name
                base = camel(wire_name)
                struct_name = "PlayerInfo" if (state == "play" and direction == "clientbound" and wire_name == "player_info") else base
                self.packets[key].append(
                    PacketDef(
                        state=state,
                        direction=direction,
                        id=key_int(id_hex),
                        wire_name=wire_name,
                        variant=base,
                        struct=struct_name,
                        body=body,
                    )
                )

    # --------------------------------------------------------------- codec gen
    def ctx_expr(self, ctx: str) -> str:
        return rust_str(ctx)

    def compare_field(self, sdef: StructDef, compare: str, fdef: FieldDef) -> FieldDef:
        for f in sdef.fields:
            if f.orig == compare:
                return f
        raise RuntimeError(f"switch {sdef.name}.{fdef.orig} references unknown field {compare}")

    def is_string_compare(self, cf: FieldDef) -> bool:
        return cf.info.get("kind") == "primitive" and cf.info.get("name") == "string"

    def key_pattern(self, key: str, string_cmp: bool) -> str:
        if string_cmp:
            return rust_str(key)
        return str(key_int(key))

    def scalar_decode(self, name: str, ctx: str) -> str:
        if name == "pstring":
            return "r.read_string()?"
        if name == "ByteArray":
            return f'r.read_byte_array_varint({self.ctx_expr(ctx)})?'
        if name in ("varint", "varlong", "u8", "i8", "u16", "i16", "i32", "i64", "bool", "f32", "f64"):
            return f"r.read_{name}()?"
        if name == "UUID":
            return "r.read_uuid()?"
        if name == "string":
            return "r.read_string()?"
        if name == "position":
            return "r.read_position()?"
        if name == "slot":
            return "r.read_slot()?"
        if name == "vec3i16":
            return "r.read_vec3i16()?"
        if name == "entityMetadata":
            return "r.read_metadata()?"
        if name == "restBuffer":
            return "r.read_rest()"
        if name == "nbt":
            return "r.read_nbt()?"
        if name == "optionalNbt":
            return "r.read_optional_nbt()?"
        raise RuntimeError(f"no decoder for {name}")

    def decode_expr(self, node: Any, hint: str, ctx: str) -> str:
        if isinstance(node, str):
            return self.scalar_decode(node, ctx)
        kind = node[0]
        if kind == "container":
            return f"{hint}::decode(r)?"
        if kind == "array":
            cfg = node[1]
            count_code = self.read_count_code(cfg, ctx)
            elem = cfg["type"]
            elem_expr = self.decode_expr(elem, hint, ctx + "[]")
            return (
                "{\n"
                f"            {count_code}\n"
                "            let mut out = Vec::with_capacity(len.min(1024));\n"
                "            for _ in 0..len {\n"
                f"                out.push({elem_expr});\n"
                "            }\n"
                "            out\n"
                "        }"
            )
        if kind == "buffer":
            cfg = node[1]
            if cfg.get("countType") == "varint":
                return f'r.read_byte_array_varint({self.ctx_expr(ctx)})?'
            if cfg.get("countType") in ("i16", "i32"):
                ct = cfg["countType"]
                return (
                    "{\n"
                    f"            let len = r.read_len_{ct}({self.ctx_expr(ctx)})?;\n"
                    "            r.read_exact(len)?.to_vec()\n"
                    "        }"
                )
            if "count" in cfg:
                return f"r.read_exact({int(cfg['count'])})?.to_vec()"
            if cfg.get("rest"):
                return "r.read_rest()"
            raise RuntimeError(f"bad buffer config {cfg}")
        if kind == "option":
            inner = self.decode_expr(node[1], hint, ctx)
            return f"if r.read_bool()? {{ Some({inner}) }} else {{ None }}"
        if kind == "mapper":
            base = node[1]["type"]
            return self.decode_expr(base, hint, ctx)
        raise RuntimeError(f"decode_expr unsupported {kind} at {ctx}")

    def read_count_code(self, cfg: dict[str, Any], ctx: str) -> str:
        if "count" in cfg:
            return f"let len: usize = {int(cfg['count'])};"
        ct = cfg.get("countType")
        if ct == "varint":
            return f"let len = r.read_len_varint({self.ctx_expr(ctx)})?;"
        if ct in ("i16", "i32"):
            return f"let len = r.read_len_{ct}({self.ctx_expr(ctx)})?;"
        raise RuntimeError(f"bad array count config {cfg}")

    def scalar_encode(self, name: str, val: str, ctx: str) -> str:
        if name == "pstring":
            return f"w.write_string({val})?;"
        if name == "ByteArray":
            return f"w.write_byte_array_varint({val}, {self.ctx_expr(ctx)})?;"
        if name in ("varint", "varlong", "u8", "i8", "u16", "i16", "i32", "i64", "bool", "f32", "f64"):
            return f"w.write_{name}(*{val})?;"
        if name == "UUID":
            return f"w.write_uuid({val})?;"
        if name == "string":
            return f"w.write_string({val})?;"
        if name == "position":
            return f"w.write_position(*{val})?;"
        if name == "slot":
            return f"w.write_slot({val})?;"
        if name == "vec3i16":
            return f"w.write_vec3i16({val})?;"
        if name == "entityMetadata":
            return f"w.write_metadata({val})?;"
        if name == "restBuffer":
            return f"w.write_bytes({val})?;"
        if name == "nbt":
            return f"w.write_nbt({val})?;"
        if name == "optionalNbt":
            return f"w.write_optional_nbt(({val}).as_deref())?;"
        raise RuntimeError(f"no encoder for {name}")

    def encode_lines(self, node: Any, hint: str, val: str, ctx: str, indent: int) -> list[str]:
        pad = " " * indent
        if isinstance(node, str):
            return [pad + self.scalar_encode(node, val, ctx)]
        kind = node[0]
        if kind == "container":
            return [pad + f"{val}.encode(w)?;"]
        if kind == "array":
            cfg = node[1]
            lines: list[str] = []
            if "count" in cfg:
                n = int(cfg["count"])
                lines.append(
                    pad
                    + f'if ({val}).len() != {n} {{ return Err(ProtoError::invalid_packet(format!("{ctx} must contain exactly {n} elements"))); }}'
                )
            else:
                ct = cfg.get("countType")
                if ct == "varint":
                    lines.append(pad + f"w.write_len_varint(({val}).len(), {self.ctx_expr(ctx)})?;")
                elif ct in ("i16", "i32"):
                    lines.append(pad + f"w.write_len_{ct}(({val}).len(), {self.ctx_expr(ctx)})?;")
                else:
                    raise RuntimeError(f"bad array count type {ct}")
            elem = cfg["type"]
            lines.append(pad + f"for item in ({val}).iter() {{")
            lines.extend(self.encode_lines(elem, hint, "item", ctx + "[]", indent + 4))
            lines.append(pad + "}")
            return lines
        if kind == "buffer":
            cfg = node[1]
            lines = []
            if "count" in cfg:
                n = int(cfg["count"])
                lines.append(
                    pad
                    + f'if ({val}).len() != {n} {{ return Err(ProtoError::invalid_packet(format!("{ctx} must contain exactly {n} bytes"))); }}'
                )
                lines.append(pad + f"w.write_bytes({val})?;")
            elif cfg.get("countType") == "varint":
                lines.append(pad + f"w.write_byte_array_varint({val}, {self.ctx_expr(ctx)})?;")
            elif cfg.get("countType") in ("i16", "i32"):
                ct = cfg["countType"]
                lines.append(pad + f"w.write_len_{ct}(({val}).len(), {self.ctx_expr(ctx)})?;")
                lines.append(pad + f"w.write_bytes({val})?;")
            elif cfg.get("rest"):
                lines.append(pad + f"w.write_bytes({val})?;")
            else:
                raise RuntimeError(f"bad buffer config {cfg}")
            return lines
        if kind == "option":
            inner = node[1]
            lines = [pad + f"w.write_bool(({val}).is_some())?;", pad + f"if let Some(inner) = ({val}).as_ref() {{"]
            lines.extend(self.encode_lines(inner, hint, "inner", ctx, indent + 4))
            lines.append(pad + "}")
            return lines
        if kind == "mapper":
            return self.encode_lines(node[1]["type"], hint, val, ctx, indent)
        raise RuntimeError(f"encode unsupported {kind} at {ctx}")

    def switch_arms(self, sdef: StructDef, fdef: FieldDef) -> tuple[Any, bool, dict[str, list[str]], str | None]:
        info = fdef.info
        cf = self.compare_field(sdef, info["compare"], fdef)
        string_cmp = self.is_string_compare(cf)
        groups: dict[str, list[str]] = {}
        for key, btype in info["key_types"].items():
            if btype == "void":
                continue
            groups.setdefault(btype, []).append(self.key_pattern(key, string_cmp))
        return cf, string_cmp, groups, info["default_node"]

    def decode_field(self, sdef: StructDef, fdef: FieldDef) -> list[str]:
        info = fdef.info
        kind = info["kind"]
        if kind == "primitive":
            return [f"let {fdef.rust} = {self.decode_expr(fdef.node, fdef.hint, fdef.orig)};"]
        if kind in ("struct", "array", "buffer", "option"):
            return [f"let {fdef.rust} = {self.decode_expr(fdef.node, fdef.hint, fdef.orig)};"]
        if kind == "mapper":
            return [f"let {fdef.rust} = {self.decode_expr(fdef.node, fdef.hint, fdef.orig)};"]
        if kind == "switch":
            cf = self.compare_field(sdef, info["compare"], fdef)
            string_cmp = self.is_string_compare(cf)
            cond = f"{cf.rust}.as_str()" if string_cmp else cf.rust
            branch_nodes = info["branch_nodes"]
            default_node = info["default_node"]
            if info["always_present"]:
                # All branches have the same scalar type. Prefer the default
                # node for decoding; both branches are wire-equivalent.
                node = default_node if default_node is not None else next(iter(branch_nodes.values()))
                return [f"let {fdef.rust} = {self.decode_expr(node, fdef.hint, fdef.orig)};"]
            if info.get("gt_zero_switch"):
                node = info["default_node"]
                body = self.decode_expr(node, fdef.hint + "Default", fdef.orig)
                return [f"let {fdef.rust} = if {cf.rust} > 0 {{ Some({body}) }} else {{ None }};"]
            lines = [f"let {fdef.rust} = match {cond} {{"]
            for key, btype in info["key_types"].items():
                if btype == "void":
                    continue
                bnode = branch_nodes[key]
                pat = self.key_pattern(key, string_cmp)
                lines.append(
                    f"    {pat} => Some({self.decode_expr(bnode, fdef.hint + 'Branch' + camel(snake(key)), fdef.orig)}),"
                )
            if info["default_type"] != "void" and default_node is not None:
                lines.append(
                    f"    _ => Some({self.decode_expr(default_node, fdef.hint + 'Default', fdef.orig)}),"
                )
            else:
                lines.append("    _ => None,")
            lines.append("};")
            return lines
        raise RuntimeError(f"decode field kind {kind}")

    def encode_field(self, sdef: StructDef, fdef: FieldDef) -> list[str]:
        info = fdef.info
        kind = info["kind"]
        val = f"&self.{fdef.rust}"
        if kind in ("primitive", "struct", "array", "buffer", "option"):
            return self.encode_lines(fdef.node, fdef.hint, val, fdef.orig, 8)
        if kind == "mapper":
            return self.encode_lines(fdef.node, fdef.hint, val, fdef.orig, 8)
        if kind == "switch":
            cf = self.compare_field(sdef, info["compare"], fdef)
            string_cmp = self.is_string_compare(cf)
            cond = f"self.{cf.rust}.as_str()" if string_cmp else f"self.{cf.rust}"
            if info["always_present"]:
                node = info["default_node"] if info["default_node"] is not None else next(iter(info["branch_nodes"].values()))
                return self.encode_lines(node, fdef.hint, val, fdef.orig, 8)
            if info.get("gt_zero_switch"):
                node = info["default_node"]
                lines = [
                    f"        if self.{cf.rust} > 0 {{",
                    f'            let sw = self.{fdef.rust}.as_ref().ok_or_else(|| ProtoError::invalid_packet(format!("{sdef.name}.{fdef.rust} is required when {cf.rust} > 0")))?;',
                ]
                lines.extend(self.encode_lines(node, fdef.hint + "Default", "sw", fdef.orig, 12))
                lines.append(f"        }} else if self.{fdef.rust}.is_some() {{")
                lines.append(
                    f'            return Err(ProtoError::invalid_packet(format!("{sdef.name}.{fdef.rust} must be None when {cf.rust} <= 0")));'
                )
                lines.append("        }")
                return lines
            # Optional switch field.
            lines = [f"        match {cond} {{"]
            groups: dict[str, list[tuple[str, Any]]] = {}
            for key, btype in info["key_types"].items():
                if btype == "void":
                    continue
                groups.setdefault(btype, []).append((key, info["branch_nodes"][key]))
            # Group keys that share the same branch node JSON.
            by_node: dict[str, tuple[list[str], Any]] = {}
            for key, btype in info["key_types"].items():
                if btype == "void":
                    continue
                bnode = info["branch_nodes"][key]
                sig = json.dumps(bnode, sort_keys=True)
                if sig not in by_node:
                    by_node[sig] = ([], bnode)
                by_node[sig][0].append(self.key_pattern(key, string_cmp))
            for pats, bnode in by_node.values():
                pat = " | ".join(pats)
                lines.append(f"            {pat} => {{")
                lines.append(
                    f'                let sw = self.{fdef.rust}.as_ref().ok_or_else(|| ProtoError::invalid_packet(format!("{sdef.name}.{fdef.rust} is required for this switch branch")))?;'
                )
                lines.extend(self.encode_lines(bnode, fdef.hint + "Branch", "sw", fdef.orig, 20))
                lines.append("            }")
            if info["default_type"] != "void" and info["default_node"] is not None:
                lines.append("            _ => {")
                lines.append(
                    f'                let sw = self.{fdef.rust}.as_ref().ok_or_else(|| ProtoError::invalid_packet(format!("{sdef.name}.{fdef.rust} is required for this switch branch")))?;'
                )
                lines.extend(self.encode_lines(info["default_node"], fdef.hint + "Default", "sw", fdef.orig, 20))
                lines.append("            }")
            else:
                lines.append("            _ => {")
                lines.append(
                    f'                if self.{fdef.rust}.is_some() {{ return Err(ProtoError::invalid_packet(format!("{sdef.name}.{fdef.rust} must be None for this switch branch"))); }}'
                )
                lines.append("            }")
            lines.append("        }")
            return lines
        raise RuntimeError(f"encode field kind {kind}")

    # ------------------------------------------------------------- sample gen
    def choose_compare_values(self, sdef: StructDef) -> dict[str, Any]:
        chosen: dict[str, Any] = {}
        for compare, fields in sdef.compare_fields.items():
            cf = self.compare_field(sdef, compare, fields[0])
            string_cmp = self.is_string_compare(cf)
            candidates: list[Any] = []
            for f in fields:
                cfg = f.info["cfg"]
                for key in cfg.get("fields", {}).keys():
                    candidates.append(key if string_cmp else key_int(key))
                if "default" in cfg:
                    candidates.append("__default__" if string_cmp else "__default__")
            if not candidates:
                candidates = ["some_other_value" if string_cmp else 42]
            # De-duplicate while preserving order.
            seen = set()
            uniq = []
            for c in candidates:
                if c not in seen:
                    seen.add(c)
                    uniq.append(c)
            if string_cmp:
                uniq = [c for c in uniq if c != "__default__"] or ["rustcraft"]

            def score(candidate: Any) -> tuple[int, int]:
                active_fields = 0
                active_bytes = 0
                for f in fields:
                    info = f.info
                    if info["always_present"]:
                        active_fields += 1
                        p = f.hint
                        continue
                    cfg = info["cfg"]
                    key = str(candidate)
                    if key in cfg.get("fields", {}):
                        bnode = cfg["fields"][key]
                    elif "default" in cfg:
                        bnode = cfg["default"]
                    else:
                        bnode = "void"
                    if self.branch_type(bnode, f.hint, f.orig) != "void":
                        active_fields += 1
                return (active_fields, active_bytes)

            chosen_val = max(uniq, key=score)
            if chosen_val == "__default__":
                # Pick a value not present in any key list.
                chosen_val = 99
                keys = {key_int(k) for f in fields for k in f.info["cfg"].get("fields", {}).keys()}
                while chosen_val in keys:
                    chosen_val += 1
            chosen[compare] = chosen_val
        return chosen

    def sample_switch_active(self, fdef: FieldDef, compare_value: Any) -> Any:
        info = fdef.info
        key = str(compare_value)
        cfg = info["cfg"]
        if key in cfg.get("fields", {}):
            return cfg["fields"][key]
        if "default" in cfg:
            return cfg["default"]
        return "void"

    def sample_node(self, node: Any, hint: str, field: FieldDef | None = None) -> str:
        if isinstance(node, str):
            if node == "varint":
                return "300"
            if node == "varlong":
                return "1_234_567_890"
            if node == "u8":
                return "200"
            if node == "i8":
                return "-5"
            if node == "u16":
                return "25565"
            if node == "i16":
                return "-123"
            if node == "i32":
                return "123456"
            if node == "i64":
                return "1_234_567_890_123"
            if node == "bool":
                return "true"
            if node == "f32":
                return "1.25"
            if node == "f64":
                return "2.5"
            if node == "UUID":
                return "uuid::Uuid::from_bytes([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15])"
            if node in ("string", "pstring"):
                if field is not None and field.orig == "inventoryType":
                    return 'String::from("EntityHorse")'
                return 'String::from("rustcraft")'
            if node == "ByteArray":
                return "vec![1, 2, 3, 4]"
            if node == "position":
                return "rc_core::BlockPos::new(100, 64, -200)"
            if node == "slot":
                return "crate::Slot::new(1, 2, 0)"
            if node == "vec3i16":
                return "crate::Vec3i16 { x: 100, y: -200, z: 300 }"
            if node == "entityMetadata":
                return (
                    "crate::EntityMetadata(vec!["
                    "crate::EntityMetadataEntry { key: 0, value: crate::MetadataValue::Int(42) }, "
                    'crate::EntityMetadataEntry { key: 1, value: crate::MetadataValue::String(String::from("hi")) }'
                    "])"
                )
            if node == "restBuffer":
                return "vec![0xde, 0xad, 0xbe, 0xef]"
            if node == "nbt":
                return "vec![0x0a, 0x00, 0x00, 0x00]"
            if node == "optionalNbt":
                return "Some(vec![0x0a, 0x00, 0x00, 0x00])"
            if node == "void":
                return "()"
            raise RuntimeError(f"no sample for {node}")
        kind = node[0]
        if kind == "container":
            return f"{hint} {{ {self.sample_struct_fields(hint)} }}"
        if kind == "array":
            cfg = node[1]
            if "count" in cfg:
                n = int(cfg["count"])
            else:
                n = 2
            elem = cfg["type"]
            vals = [self.sample_node(elem, hint, field) for _ in range(n)]
            return "vec![" + ", ".join(vals) + "]"
        if kind == "buffer":
            return "vec![1, 2, 3, 4]"
        if kind == "option":
            return f"Some({self.sample_node(node[1], hint, field)})"
        if kind == "mapper":
            mappings = node[1].get("mappings", {})
            if mappings:
                first = next(iter(mappings.keys()))
                return str(key_int(first))
            return self.sample_node(node[1]["type"], hint, field)
        raise RuntimeError(f"sample unsupported {kind}")

    def sample_struct_fields(self, struct_name: str) -> str:
        sdef = self.structs[struct_name]
        chosen = self.choose_compare_values(sdef)
        parts = []
        for f in sdef.fields:
            if f.orig in chosen:
                val = chosen[f.orig]
                if isinstance(val, str) and self.is_string_compare(f):
                    expr = f"String::from({rust_str(val)})"
                elif isinstance(val, int):
                    expr = str(val)
                else:
                    expr = self.sample_node(f.node, f.hint, f)
            elif f.info.get("kind") == "switch":
                cf = self.compare_field(sdef, f.info["compare"], f)
                cval = chosen.get(cf.orig)
                if f.info["always_present"]:
                    bnode = self.sample_switch_active(f, cval)
                    expr = self.sample_node(bnode, f.hint, f)
                else:
                    bnode = self.sample_switch_active(f, cval)
                    if self.branch_type(bnode, f.hint, f.orig) == "void":
                        expr = "None"
                    else:
                        expr = f"Some({self.sample_node(bnode, f.hint, f)})"
            else:
                expr = self.sample_node(f.node, f.hint, f)
            parts.append(f"{f.rust}: {expr}")
        return ", ".join(parts)

    def sample_value_for_packet(self, sdef: StructDef) -> str:
        return f"{sdef.name} {{ {self.sample_struct_fields(sdef.name)} }}"

    # ------------------------------------------------------------------ output
    def struct_code(self, name: str) -> list[str]:
        sdef = self.structs[name]
        out: list[str] = []
        out.append("#[derive(Clone, Debug, PartialEq)]")
        out.append(f"pub struct {name} {{")
        for f in sdef.fields:
            doc = self.field_doc(sdef, f)
            if doc:
                out.append(f"    /// {doc}")
            out.append(f"    pub {f.rust}: {f.rust_type},")
        out.append("}")
        out.append("")
        out.append(f"impl {name} {{")
        out.append("    pub fn decode(r: &mut Reader<'_>) -> Result<Self> {")
        if not sdef.fields:
            out.append("        let _ = r;")
        for f in sdef.fields:
            for line in self.decode_field(sdef, f):
                out.append("        " + line)
        out.append("        Ok(Self {")
        for f in sdef.fields:
            out.append(f"            {f.rust},")
        out.append("        })")
        out.append("    }")
        out.append("")
        out.append("    pub fn encode(&self, w: &mut Writer) -> Result<()> {")
        if not sdef.fields:
            out.append("        let _ = w;")
        for f in sdef.fields:
            out.extend(self.encode_field(sdef, f))
        out.append("        Ok(())")
        out.append("    }")
        out.append("}")
        out.append("")
        return out

    def generate(self) -> str:
        self.collect()
        out: list[str] = []
        out.append("// @generated by tools/gen_packets.py from PrismarineJS/minecraft-data protocol.json (MIT).")
        out.append("// Do not edit by hand; adjust the generator and regenerate.")
        out.append("#![allow(clippy::all)]")
        out.append("#![allow(unused_imports)]")
        out.append("use crate::error::{ProtoError, Result};")
        out.append("use crate::{Reader, State, Writer};")
        out.append("use uuid::Uuid;")
        out.append("")

        # One module per state, with self-contained clientbound/serverbound
        # submodules. Struct names may repeat across directions (KeepAlive,
        # Chat, Ping, ...) without colliding.
        for state in ("handshaking", "status", "login", "play"):
            dirs = [
                (direction, self.packets.get((state, direction), []))
                for direction in ("clientbound", "serverbound")
            ]
            dirs = [(direction, packets) for direction, packets in dirs if packets]
            if not dirs:
                continue
            out.append(f"pub mod {state} {{")
            for direction, packets in dirs:
                out.append(f"    pub mod {direction} {{")
                out.append("        use crate::error::{ProtoError, Result};")
                out.append("        use crate::{BlockPos, EntityMetadata as Metadata, Reader, Slot, State, Vec3i16, Writer};")
                out.append("        use uuid::Uuid;")
                out.append("")
                self.structs = {}
                for p in packets:
                    if p.struct == "PlayerInfo":
                        continue
                    built = self.resolve_struct(p.body, p.struct, top=True)
                    if built != p.struct:
                        raise RuntimeError(f"packet struct mismatch {built} != {p.struct}")
                for name in sorted(self.structs):
                    out.extend(self.struct_code(name))
                if any(p.struct == "PlayerInfo" for p in packets):
                    out.extend(self.player_info_code())
                out.append("        #[derive(Clone, Debug, PartialEq)]")
                out.append("        pub enum Packet {")
                for p in packets:
                    out.append(f"            {p.variant}({p.struct}),")
                out.append("        }")
                out.append("")
                out.append("        impl Packet {")
                out.append("            pub fn id(&self) -> i32 {")
                out.append("                match self {")
                for p in packets:
                    out.append(f"                    Packet::{p.variant}(_) => {p.id},")
                out.append("                }")
                out.append("            }")
                out.append("")
                out.append("            pub fn name(&self) -> &'static str {")
                out.append("                match self {")
                for p in packets:
                    out.append(f"                    Packet::{p.variant}(_) => {rust_str(p.wire_name)},")
                out.append("                }")
                out.append("            }")
                out.append("")
                out.append("            /// Protocol 47 packet ids and wire names in this state and direction.")
                out.append("            pub const PACKET_IDS: &'static [(i32, &'static str)] = &[")
                for p in packets:
                    out.append(f"                ({p.id:#04x}, {rust_str(p.wire_name)}),")
                out.append("            ];")
                out.append("")
                out.append("            pub fn encode_payload(&self, w: &mut Writer) -> Result<()> {")
                out.append("                match self {")
                for p in packets:
                    out.append(f"                    Packet::{p.variant}(p) => p.encode(w),")
                out.append("                }")
                out.append("            }")
                out.append("")
                out.append("            pub fn decode_payload(id: i32, payload: &[u8]) -> Result<Self> {")
                out.append("                let mut r = Reader::new(payload);")
                out.append("                let packet = match id {")
                for p in packets:
                    out.append(f"                    {p.id} => Packet::{p.variant}({p.struct}::decode(&mut r)?),")
                out.append("                    other => return Err(ProtoError::UnknownPacketId { state: State::" + camel(state) + ", id: other }),")
                out.append("                };")
                out.append("                r.finish()?;")
                out.append("                Ok(packet)")
                out.append("            }")
                out.append("        }")
                out.append("")
                out.append("        #[cfg(test)]")
                out.append("        mod tests {")
                out.append("            use super::*;")
                out.append("            #[test]")
                out.append("            fn roundtrips_every_packet() {")
                out.append("                let packets = vec![")
                for p in packets:
                    if p.struct == "PlayerInfo":
                        for action in range(5):
                            out.append(f"                    Packet::{p.variant}(sample_player_info({action})),")
                    else:
                        sdef = self.structs[p.struct]
                        out.append(f"                    Packet::{p.variant}({self.sample_value_for_packet(sdef)}),")
                out.append("                ];")
                out.append("                for packet in packets {")
                out.append("                    let id = packet.id();")
                out.append("                    let mut w = Writer::new();")
                out.append("                    packet.encode_payload(&mut w).expect(\"encode\");")
                out.append("                    let decoded = Packet::decode_payload(id, w.as_slice())")
                out.append("                        .unwrap_or_else(|e| panic!(\"decode {} ({:#04x}): {e}\", packet.name(), id));")
                out.append("                    assert_eq!(packet, decoded, \"roundtrip {} ({:#04x})\", packet.name(), id);")
                out.append("                }")
                out.append("            }")
                out.append("        }")
                out.append("    }")
                out.append("")
            out.append("}")
            out.append("")

        # Top-level clientbound / serverbound enums.
        out.extend(self.top_enum_code("ClientboundPacket", [
            ("Status", "status", "clientbound"),
            ("Login", "login", "clientbound"),
            ("Play", "play", "clientbound"),
        ]))
        out.extend(self.top_enum_code("ServerboundPacket", [
            ("Handshaking", "handshaking", "serverbound"),
            ("Status", "status", "serverbound"),
            ("Login", "login", "serverbound"),
            ("Play", "play", "serverbound"),
        ]))
        return "\n".join(out) + "\n"

    def field_doc(self, sdef: StructDef, f: FieldDef) -> str:
        info = f.info
        if info.get("kind") == "mapper":
            mappings = info["mappings"]
            items = ", ".join(f"{k} = {v}" for k, v in mappings.items())
            return f"Mapper values: {items}."
        if info.get("kind") == "switch":
            for f2 in sdef.fields:
                if f2 is f:
                    pass
            if f.rust == "type_":
                pass
        return ""

    def player_info_code(self) -> list[str]:
        return [
            "#[derive(Clone, Debug, PartialEq)]",
            "pub struct PlayerInfoProperty {",
            "    pub name: String,",
            "    pub value: String,",
            "    pub signature: Option<String>,",
            "}",
            "",
            "impl PlayerInfoProperty {",
            "    pub fn decode(r: &mut Reader<'_>) -> Result<Self> {",
            "        let name = r.read_string()?;",
            "        let value = r.read_string()?;",
            "        let signature = if r.read_bool()? { Some(r.read_string()?) } else { None };",
            "        Ok(Self { name, value, signature })",
            "    }",
            "    pub fn encode(&self, w: &mut Writer) -> Result<()> {",
            "        w.write_string(&self.name)?;",
            "        w.write_string(&self.value)?;",
            "        w.write_bool(self.signature.is_some())?;",
            "        if let Some(sig) = &self.signature {",
            "            w.write_string(sig)?;",
            "        }",
            "        Ok(())",
            "    }",
            "}",
            "",
            "/// Action-dependent payload for one Player Info entry (1.8.9 action 0..=4).",
            "#[derive(Clone, Debug, PartialEq)]",
            "pub enum PlayerInfoEntryData {",
            "    AddPlayer {",
            "        name: String,",
            "        properties: Vec<PlayerInfoProperty>,",
            "        gamemode: i32,",
            "        ping: i32,",
            "        display_name: Option<String>,",
            "    },",
            "    UpdateGameMode {",
            "        gamemode: i32,",
            "    },",
            "    UpdateLatency {",
            "        ping: i32,",
            "    },",
            "    UpdateDisplayName {",
            "        display_name: Option<String>,",
            "    },",
            "    RemovePlayer,",
            "}",
            "",
            "impl PlayerInfoEntryData {",
            "    pub fn action(&self) -> i32 {",
            "        match self {",
            "            Self::AddPlayer { .. } => 0,",
            "            Self::UpdateGameMode { .. } => 1,",
            "            Self::UpdateLatency { .. } => 2,",
            "            Self::UpdateDisplayName { .. } => 3,",
            "            Self::RemovePlayer => 4,",
            "        }",
            "    }",
            "}",
            "",
            "#[derive(Clone, Debug, PartialEq)]",
            "pub struct PlayerInfoEntry {",
            "    pub uuid: Uuid,",
            "    pub data: PlayerInfoEntryData,",
            "}",
            "",
            "impl PlayerInfoEntry {",
            "    pub fn decode(r: &mut Reader<'_>, action: i32) -> Result<Self> {",
            "        let uuid = r.read_uuid()?;",
            "        let data = match action {",
            "            0 => {",
            "                let name = r.read_string()?;",
            "                let count = r.read_len_varint(\"player_info.properties\")?;",
            "                let mut properties = Vec::with_capacity(count.min(64));",
            "                for _ in 0..count {",
            "                    properties.push(PlayerInfoProperty::decode(r)?);",
            "                }",
            "                let gamemode = r.read_varint()?;",
            "                let ping = r.read_varint()?;",
            "                let display_name = if r.read_bool()? { Some(r.read_string()?) } else { None };",
            "                PlayerInfoEntryData::AddPlayer { name, properties, gamemode, ping, display_name }",
            "            }",
            "            1 => PlayerInfoEntryData::UpdateGameMode { gamemode: r.read_varint()? },",
            "            2 => PlayerInfoEntryData::UpdateLatency { ping: r.read_varint()? },",
            "            3 => {",
            "                let display_name = if r.read_bool()? { Some(r.read_string()?) } else { None };",
            "                PlayerInfoEntryData::UpdateDisplayName { display_name }",
            "            }",
            "            4 => PlayerInfoEntryData::RemovePlayer,",
            "            other => return Err(ProtoError::invalid_packet(format!(\"unknown player info action {other}\"))),",
            "        };",
            "        Ok(Self { uuid, data })",
            "    }",
            "",
            "    pub fn encode(&self, w: &mut Writer) -> Result<()> {",
            "        w.write_uuid(&self.uuid)?;",
            "        match &self.data {",
            "            PlayerInfoEntryData::AddPlayer { name, properties, gamemode, ping, display_name } => {",
            "                w.write_string(name)?;",
            "                w.write_len_varint(properties.len(), \"player_info.properties\")?;",
            "                for prop in properties {",
            "                    prop.encode(w)?;",
            "                }",
            "                w.write_varint(*gamemode)?;",
            "                w.write_varint(*ping)?;",
            "                w.write_bool(display_name.is_some())?;",
            "                if let Some(display_name) = display_name {",
            "                    w.write_string(display_name)?;",
            "                }",
            "            }",
            "            PlayerInfoEntryData::UpdateGameMode { gamemode } => w.write_varint(*gamemode)?,",
            "            PlayerInfoEntryData::UpdateLatency { ping } => w.write_varint(*ping)?,",
            "            PlayerInfoEntryData::UpdateDisplayName { display_name } => {",
            "                w.write_bool(display_name.is_some())?;",
            "                if let Some(display_name) = display_name {",
            "                    w.write_string(display_name)?;",
            "                }",
            "            }",
            "            PlayerInfoEntryData::RemovePlayer => {}",
            "        }",
            "        Ok(())",
            "    }",
            "}",
            "",
            "#[derive(Clone, Debug, PartialEq)]",
            "pub struct PlayerInfo {",
            "    /// Action: 0 = add_player, 1 = update_game_mode, 2 = update_latency, 3 = update_display_name, 4 = remove_player.",
            "    pub action: i32,",
            "    pub data: Vec<PlayerInfoEntry>,",
            "}",
            "",
            "impl PlayerInfo {",
            "    pub fn decode(r: &mut Reader<'_>) -> Result<Self> {",
            "        let action = r.read_varint()?;",
            "        if !(0..=4).contains(&action) {",
            "            return Err(ProtoError::invalid_packet(format!(\"unknown player info action {action}\")));",
            "        }",
            "        let count = r.read_len_varint(\"player_info.data\")?;",
            "        let mut data = Vec::with_capacity(count.min(256));",
            "        for _ in 0..count {",
            "            data.push(PlayerInfoEntry::decode(r, action)?);",
            "        }",
            "        Ok(Self { action, data })",
            "    }",
            "",
            "    pub fn encode(&self, w: &mut Writer) -> Result<()> {",
            "        if !(0..=4).contains(&self.action) {",
            "            return Err(ProtoError::invalid_packet(format!(\"unknown player info action {}\", self.action)));",
            "        }",
            "        for entry in &self.data {",
            "            if entry.data.action() != self.action {",
            "                return Err(ProtoError::invalid_packet(\"player info entry variant does not match packet action\"));",
            "            }",
            "        }",
            "        w.write_varint(self.action)?;",
            "        w.write_len_varint(self.data.len(), \"player_info.data\")?;",
            "        for entry in &self.data {",
            "            entry.encode(w)?;",
            "        }",
            "        Ok(())",
            "    }",
            "}",
            "",
            "/// Builders used by tests and high-level helpers.",
            "impl PlayerInfoEntry {",
            "    pub fn add_player(uuid: Uuid, name: impl Into<String>, gamemode: i32, ping: i32) -> Self {",
            "        Self {",
            "            uuid,",
            "            data: PlayerInfoEntryData::AddPlayer {",
            "                name: name.into(),",
            "                properties: Vec::new(),",
            "                gamemode,",
            "                ping,",
            "                display_name: None,",
            "            },",
            "        }",
            "    }",
            "}",
            "",
            "/// Build a valid sample packet for tests; `action` selects the entry variant.",
            "pub fn sample_player_info(action: i32) -> PlayerInfo {",
            "    let uuid = Uuid::from_bytes([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);",
            "    let entry = match action {",
            "        0 => PlayerInfoEntry {",
            "            uuid,",
            "            data: PlayerInfoEntryData::AddPlayer {",
            "                name: String::from(\"Alex\"),",
            "                properties: vec![PlayerInfoProperty {",
            "                    name: String::from(\"textures\"),",
            "                    value: String::from(\"abc\"),",
            "                    signature: Some(String::from(\"sig\")),",
            "                }],",
            "                gamemode: 0,",
            "                ping: 42,",
            "                display_name: Some(String::from(\"Alex\")),",
            "            },",
            "        },",
            "        1 => PlayerInfoEntry { uuid, data: PlayerInfoEntryData::UpdateGameMode { gamemode: 1 } },",
            "        2 => PlayerInfoEntry { uuid, data: PlayerInfoEntryData::UpdateLatency { ping: 7 } },",
            "        3 => PlayerInfoEntry { uuid, data: PlayerInfoEntryData::UpdateDisplayName { display_name: None } },",
            "        4 => PlayerInfoEntry { uuid, data: PlayerInfoEntryData::RemovePlayer },",
            "        _ => panic!(\"invalid sample action\"),",
            "    };",
            "    PlayerInfo { action, data: vec![entry] }",
            "}",
            "",
        ]

    def top_enum_code(self, enum_name: str, arms: list[tuple[str, str, str]]) -> list[str]:
        out: list[str] = []
        out.append("#[derive(Clone, Debug, PartialEq)]")
        out.append(f"pub enum {enum_name} {{")
        for variant, state, direction in arms:
            out.append(f"    {variant}({state}::{direction}::Packet),")
        out.append("}")
        out.append("")
        out.append(f"impl {enum_name} {{")
        out.append("    pub fn state(&self) -> State {")
        out.append("        match self {")
        for variant, state, _ in arms:
            out.append(f"            Self::{variant}(_) => State::{camel(state)},")
        out.append("        }")
        out.append("    }")
        out.append("")
        out.append("    pub fn id(&self) -> i32 {")
        out.append("        match self {")
        for variant, _, _ in arms:
            out.append(f"            Self::{variant}(p) => p.id(),")
        out.append("        }")
        out.append("    }")
        out.append("")
        out.append("    pub fn name(&self) -> &'static str {")
        out.append("        match self {")
        for variant, _, _ in arms:
            out.append(f"            Self::{variant}(p) => p.name(),")
        out.append("        }")
        out.append("    }")
        out.append("")
        out.append("    /// Encode packet id plus payload.")
        out.append("    pub fn encode(&self) -> Result<Vec<u8>> {")
        out.append("        let mut w = Writer::new();")
        if enum_name == "ServerboundPacket":
            # The legacy (pre-1.7) ping id 0xFE is a single raw byte on the
            # wire, not a VarInt, and is handled before normal framing.
            out.append("        if let Self::Handshaking(handshaking::serverbound::Packet::LegacyServerListPing(_)) = self {")
            out.append("            w.write_u8(0xfe)?;")
            out.append("        } else {")
            out.append("            w.write_varint(self.id())?;")
            out.append("        }")
        else:
            out.append("        w.write_varint(self.id())?;")
        out.append("        self.encode_payload(&mut w)?;")
        out.append("        Ok(w.into_inner())")
        out.append("    }")
        out.append("")
        out.append("    pub fn encode_payload(&self, w: &mut Writer) -> Result<()> {")
        out.append("        match self {")
        for variant, _, _ in arms:
            out.append(f"            Self::{variant}(p) => p.encode_payload(w),")
        out.append("        }")
        out.append("    }")
        out.append("")
        out.append("    pub fn decode(state: State, id: i32, payload: &[u8]) -> Result<Self> {")
        out.append("        match state {")
        for variant, state, direction in arms:
            out.append(f"            State::{camel(state)} => Ok(Self::{variant}({state}::{direction}::Packet::decode_payload(id, payload)?)),")
        covered = {camel(state) for _, state, _ in arms}
        for missing in ("Handshaking", "Status", "Login", "Play"):
            if missing not in covered:
                out.append(
                    f'            State::{missing} => Err(ProtoError::invalid_packet("no {enum_name} in state {missing}")),'
                )
        out.append("        }")
        out.append("    }")
        out.append("")
        out.append("    /// Decode a byte slice containing packet id plus payload.")
        out.append("    pub fn decode_bytes(state: State, bytes: &[u8]) -> Result<Self> {")
        if enum_name == "ServerboundPacket":
            out.append("        if state == State::Handshaking && bytes.first() == Some(&0xfe) {")
            out.append("            return Self::decode(state, 0xfe, &bytes[1..]);")
            out.append("        }")
        out.append("        let mut r = Reader::new(bytes);")
        out.append("        let id = r.read_varint()?;")
        out.append("        let rest = r.read_rest();")
        out.append("        Self::decode(state, id, &rest)")
        out.append("    }")
        out.append("}")
        out.append("")
        return out


def sample_player_info(action: int) -> str:
    uuid = "uuid::Uuid::from_bytes([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15])"
    if action == 0:
        entry = (
            f'PlayerInfoEntry {{ uuid: {uuid}, data: PlayerInfoEntryData::AddPlayer {{ '
            'name: String::from("Alex"), properties: vec![PlayerInfoProperty { '
            'name: String::from("textures"), value: String::from("abc"), signature: Some(String::from("sig")) }], '
            "gamemode: 0, ping: 42, display_name: Some(String::from(\"Alex\")) } } }"
        )
    elif action == 1:
        entry = f"PlayerInfoEntry {{ uuid: {uuid}, data: PlayerInfoEntryData::UpdateGameMode {{ gamemode: 1 }} }}"
    elif action == 2:
        entry = f"PlayerInfoEntry {{ uuid: {uuid}, data: PlayerInfoEntryData::UpdateLatency {{ ping: 7 }} }}"
    elif action == 3:
        entry = f"PlayerInfoEntry {{ uuid: {uuid}, data: PlayerInfoEntryData::UpdateDisplayName {{ display_name: None }} }}"
    else:
        entry = f"PlayerInfoEntry {{ uuid: {uuid}, data: PlayerInfoEntryData::RemovePlayer }}"
    return f"PlayerInfo {{ action: {action}, data: vec![{entry}] }}"


def main() -> None:
    if len(sys.argv) != 3:
        print(__doc__)
        sys.exit(2)
    schema_path = Path(sys.argv[1])
    out_path = Path(sys.argv[2])
    schema = json.loads(schema_path.read_text(encoding="utf-8"))
    gen = Generator(schema)
    code = gen.generate()
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(code, encoding="utf-8")
    total = sum(len(v) for v in gen.packets.values())
    print(f"generated {total} packets, {len(gen.structs)} containers -> {out_path} ({len(code.splitlines())} lines)")


if __name__ == "__main__":
    main()
