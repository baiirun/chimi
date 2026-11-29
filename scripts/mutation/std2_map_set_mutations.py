"""Mutants of std/map and std/set: the native tree in
runtime/chimi-runtime/src/heap/map.rs and its intrinsics, the interpreter's
tree in src/execution.rs, the Chimi
wrappers in std/map.chimi, and the key requirements in src/operations.rs.
The two backends are mutated separately because std_modules compares both
against the same expected files.

Run: scripts/mutation/mutate.py scripts/mutation/std2_map_set_mutations.py
A value-changing mutant must turn a std-tests/map or std-tests/set program
(either backend) or the std_modules key-requirement test red; the filter
"standard_" selects the expected-outcome programs and the std-tests `test`
modules. Rebalancing changes no value, so its mutants are judged by the AVL
checks instead: tests/fixtures/native-map-runtime.c (through the cli test
native_map_removal_keeps_the_tree_balanced) for the native tree, and the map
unit tests in src/execution.rs for the interpreter's (CHI-196).
Results: scripts/mutation/std2_map_set_results.txt.
"""

CRATE = "compiler/chimi"

TREE = "../../runtime/chimi-runtime/src/heap/map.rs"
COLLECTIONS = "../../runtime/chimi-runtime/src/intrinsics/collections.rs"
EXECUTION = "src/execution.rs"
DEBUG = "src/execution/debug.rs"
REGISTRY = "src/operations.rs"
MAP = "std/map.chimi"


def programs(name, file, edits):
    return dict(name=name, file=file, edits=edits, targets=["std_modules"],
                filter="standard_")


def native_tree(name, edits):
    # Rebalancing changes no value, so the tree fixture checks it.
    return dict(name=name, file=TREE, edits=edits, targets=["cli"],
                filter="native_map_removal_keeps_the_tree_balanced")


def interpreter_tree(name, edits):
    # The interpreter's twin of the fixture: the map unit tests in execution.rs.
    return dict(name=name, file=EXECUTION, edits=edits, targets=["lib"], filter="map_")


def requirements(name, file, edits):
    # The typing test lives in std_modules beside the programs.
    return dict(name=name, file=file, edits=edits, targets=["std_modules"],
                filter="map_and_set_state_their_key_requirements")


MUTATIONS = [
    native_tree("native map remove skips rebalancing on the left", [(
        "                balance(self::node((*node).key, (*node).value, left, (*node).right))\n            };",
        "                self::node((*node).key, (*node).value, left, (*node).right)\n            };")]),
    native_tree("native map remove skips rebalancing on the right", [(
        "                balance(self::node((*node).key, (*node).value, (*node).left, right))\n            };",
        "                self::node((*node).key, (*node).value, (*node).left, right)\n            };")]),
    native_tree("native map remove with two children skips rebalancing", [(
        "        balance(self::node((*least).key, (*least).value, (*node).left, right))",
        "        self::node((*least).key, (*least).value, (*node).left, right)")]),
    native_tree("native map remove_least skips rebalancing", [(
        "        let left = remove_least((*node).left, least);\n        balance(self::node((*node).key, (*node).value, left, (*node).right))",
        "        let left = remove_least((*node).left, least);\n        self::node((*node).key, (*node).value, left, (*node).right)")]),
    native_tree("native map put skips rebalancing on the left", [(
        "            return balance(self::node((*node).key, (*node).value, left, (*node).right));",
        "            return self::node((*node).key, (*node).value, left, (*node).right);")]),
    native_tree("native map put skips rebalancing on the right", [(
        "        let right = put((*node).right, key, value);\n        balance(self::node((*node).key, (*node).value, (*node).left, right))",
        "        let right = put((*node).right, key, value);\n        self::node((*node).key, (*node).value, (*node).left, right)")]),
    native_tree("native map balance never double-rotates a left-heavy node", [(
        "            let node = if height((*left).right) > height((*left).left) {",
        "            let node = if false {")]),
    native_tree("native map balance never double-rotates a right-heavy node", [(
        "            let node = if height((*right).left) > height((*right).right) {",
        "            let node = if false {")]),
    native_tree("native map balance tolerates a difference of two", [(
        "        if difference > 1 {",
        "        if difference > 2 {")]),
    interpreter_tree("interpreter map put skips rebalancing", [(
        "    };\n    map_balance(updated)\n}",
        "    };\n    updated\n}")]),
    interpreter_tree("interpreter map balance never double-rotates a left-heavy node", [(
        "        if map_height(&left.left) < map_height(&left.right) {",
        "        if false {")]),
    interpreter_tree("interpreter map balance never double-rotates a right-heavy node", [(
        "        if map_height(&right.right) < map_height(&right.left) {",
        "        if false {")]),
    interpreter_tree("interpreter map balance tolerates a difference of two", [(
        "    if balance < -1 {",
        "    if balance < -2 {")]),
    interpreter_tree("interpreter map remove skips rebalancing", [(
        "        Some(Some(map_balance(map_node(\n            node.key.clone(),\n            node.value.clone(),\n            left,\n            right,\n        ))))",
        "        Some(Some(map_node(\n            node.key.clone(),\n            node.value.clone(),\n            left,\n            right,\n        )))")]),
    interpreter_tree("interpreter map remove with two children skips rebalancing", [(
        "                Some(map_balance(map_node(\n                    least.key.clone(),\n                    least.value.clone(),\n                    left.clone(),\n                    rest,\n                )))",
        "                Some(map_node(\n                    least.key.clone(),\n                    least.value.clone(),\n                    left.clone(),\n                    rest,\n                ))")]),
    interpreter_tree("interpreter map remove_least skips rebalancing", [(
        "    let rebuilt = map_balance(map_node(\n        node.key.clone(),\n        node.value.clone(),\n        rest,\n        node.right.clone(),\n    ));",
        "    let rebuilt = map_node(\n        node.key.clone(),\n        node.value.clone(),\n        rest,\n        node.right.clone(),\n    );")]),
    programs("native map remove of a node without a left child drops its right subtree", TREE, [(
        "        if (*node).left.is_null() {\n            return (*node).right;\n        }",
        "        if (*node).left.is_null() {\n            return (*node).left;\n        }")]),
    programs("interpreter map remove of a node without a left child drops its right subtree", EXECUTION, [(
        "(None, right) => right.clone(),",
        "(None, _) => None,")]),
    programs("native map put replaces the held equal key", TREE, [(
        "            return self::node((*node).key, value, (*node).left, (*node).right);",
        "            return self::node(key, value, (*node).left, (*node).right);")]),
    programs("native map size is one short for a leaf", TREE, [(
        "unsafe { 1 + size((*node).left) + size((*node).right) }",
        "unsafe { i64::from(!(*node).left.is_null() || !(*node).right.is_null()) + size((*node).left) + size((*node).right) }")]),
    programs("native reduce_entries visits entries in descending order", COLLECTIONS, [(
        "        let entries = map::entries(root);\n",
        "        let mut entries = map::entries(root);\n        entries.reverse();\n")]),
    programs("Map.merge lets the base win over overrides", MAP, [(
        "reduce_entries(overrides, map, put)",
        "reduce_entries(map, overrides, put)")]),
    programs("Map.from keeps the first pair for a repeated key", MAP, [(
        "(key, value) -> put(map, key, value)",
        "(key, value) -> case has_key(map, key) {\n        True -> map\n        False -> put(map, key, value)\n      }")]),
    programs("interpreter Set renders in Map's form", DEBUG, [(
        'self.composite("Set ", "{", "}", true, parts);',
        'self.composite("Map ", "{", "}", true, parts);')]),
    requirements("Map.reduce no longer requires an ordered key", REGISTRY, [(
        '    requires("std/map.reduce", "K", ValueProperty::Ordered),\n', "")]),
    requirements("Set items are no longer required to be equatable (no T4300)", REGISTRY, [
        ('    requires("std/set.empty", "T", ValueProperty::Equatable),\n', ""),
        ('    requires("std/set.contains", "T", ValueProperty::Equatable),\n', ""),
        ('    requires("std/set.add", "T", ValueProperty::Equatable),\n', ""),
        ('    requires("std/set.remove", "T", ValueProperty::Equatable),\n', "")]),
]
