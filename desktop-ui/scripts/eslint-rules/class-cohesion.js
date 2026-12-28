function memberName(member) {
  const key = member.key;
  if (!key) return null;
  if (key.type === "PrivateIdentifier") return `#${key.name}`;
  if (key.type === "Identifier" && !member.computed) return key.name;
  if (key.type === "Literal") return String(key.value);
  return null;
}

const CLASS_NODES = new Set(["ClassBody", "ClassDeclaration", "ClassExpression"]);
const SKIP_KEYS = new Set(["parent", "loc", "range"]);

function startsNewThis(node) {
  if (CLASS_NODES.has(node.type)) return true;
  const isFunction = node.type === "FunctionDeclaration" || node.type === "FunctionExpression";
  return isFunction && node.parent?.type !== "MethodDefinition";
}

function thisMemberName(node) {
  if (node.type !== "MemberExpression" || node.object.type !== "ThisExpression" || node.computed) {
    return null;
  }
  const p = node.property;
  if (p.type === "PrivateIdentifier") return `#${p.name}`;
  return p.type === "Identifier" ? p.name : null;
}

function childNodes(node) {
  const out = [];
  for (const [key, value] of Object.entries(node)) {
    if (SKIP_KEYS.has(key)) continue;
    if (Array.isArray(value)) out.push(...value.filter((v) => typeof v?.type === "string"));
    else if (typeof value?.type === "string") out.push(value);
  }
  return out;
}

function thisUses(node, out = new Set()) {
  if (startsNewThis(node)) return out;
  const name = thisMemberName(node);
  if (name) out.add(name);
  for (const child of childNodes(node)) thisUses(child, out);
  return out;
}

function makeUnionFind(n) {
  const parent = Array.from({ length: n }, (_, i) => i);
  const find = (i) => (parent[i] === i ? i : (parent[i] = find(parent[i])));
  return { find, union: (a, b) => (parent[find(a)] = find(b)) };
}

export default {
  meta: {
    type: "suggestion",
    docs: {
      description: "Flag classes whose members fall into groups that never use each other (LCOM4).",
    },
    schema: [
      {
        type: "object",
        properties: {
          maxGroups: { type: "integer", minimum: 1 },
          minGroupLines: { type: "integer", minimum: 1 },
        },
        additionalProperties: false,
      },
    ],
  },
  create(context) {
    const { maxGroups = 1, minGroupLines = 40 } = context.options[0] ?? {};

    function check(classNode) {
      if (classNode.superClass || classNode.implements?.length) return;
      const members = classNode.body.body
        .filter((m) => !(m.type === "MethodDefinition" && m.kind === "constructor"))
        .filter((m) => m.type !== "StaticBlock" && !m.static)
        .map((m) => ({ node: m, name: memberName(m) }))
        .filter((m) => m.name !== null);
      if (members.length <= maxGroups) return;

      const index = new Map();
      for (const m of members) if (!index.has(m.name)) index.set(m.name, index.size);
      const uf = makeUnionFind(index.size);
      for (const m of members) {
        const from = index.get(m.name);
        for (const used of thisUses(m.node.value ?? m.node)) {
          const to = index.get(used);
          if (to !== undefined) uf.union(from, to);
        }
      }

      const groups = new Map();
      for (const m of members) {
        const root = uf.find(index.get(m.name));
        const group = groups.get(root) ?? { lines: 0, members: [] };
        const lines = m.node.loc.end.line - m.node.loc.start.line + 1;
        group.lines += lines;
        group.members.push({ name: m.name, lines });
        groups.set(root, group);
      }
      const substantial = [...groups.values()]
        .filter((g) => g.lines >= minGroupLines)
        .sort((a, b) => b.lines - a.lines);
      if (substantial.length <= maxGroups) return;

      const describe = (g) =>
        g.members
          .sort((a, b) => b.lines - a.lines)
          .slice(0, 3)
          .map((m) => m.name)
          .join(", ") + (g.members.length > 3 ? ", …" : "");
      const name = classNode.id?.name ?? "This class";
      context.report({
        node: classNode.id ?? classNode,
        message: `${name} holds ${substantial.length} groups of members that never use each other: ${substantial
          .map((g) => `[${describe(g)}]`)
          .join(" · ")}. Each group could be its own class.`,
      });
    }

    return { ClassDeclaration: check, ClassExpression: check };
  },
};
