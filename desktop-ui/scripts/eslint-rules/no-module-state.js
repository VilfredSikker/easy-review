const FUNCTIONS = new Set(["FunctionDeclaration", "FunctionExpression", "ArrowFunctionExpression"]);

function isModuleScript(element) {
  return element.startTag.attributes.some(
    (attribute) =>
      attribute.key?.name === "module" ||
      (attribute.key?.name === "context" && attribute.value?.[0]?.value === "module"),
  );
}

function atModuleLevel(context, node) {
  const ancestors = context.sourceCode.getAncestors(node);
  if (ancestors.some((a) => FUNCTIONS.has(a.type) || (a.type === "PropertyDefinition" && !a.static))) return false;
  if (!context.filename.endsWith(".svelte")) return true;
  const script = ancestors.find((a) => a.type === "SvelteScriptElement");
  return script !== undefined && isModuleScript(script);
}

function isStateRune(callee) {
  if (callee.type === "Identifier") return callee.name === "$state";
  return callee.type === "MemberExpression" && callee.object.name === "$state";
}

function isEffectRoot(callee) {
  return callee.type === "MemberExpression" && callee.object.name === "$effect" && callee.property.name === "root";
}

function instanceKind(node) {
  if (node?.type === "NewExpression") return "new";
  if (node?.type === "CallExpression" && isStateRune(node.callee)) return "state";
  return null;
}

export default {
  meta: {
    type: "problem",
    schema: [],
    messages: {
      state: "Module-level $state is shared by every window part (ADR 0161). Create it in a component and pass it by context.",
      root: "A module-level $effect.root never stops (ADR 0161).",
      instance: "An exported instance is a global store (ADR 0161). Export the class and create it in a layout.",
    },
  },
  create(context) {
    const declared = new Map();
    const exported = [];
    const reportExport = (node, init) => {
      if (instanceKind(init) === "new") context.report({ node, messageId: "instance" });
    };
    return {
      CallExpression(node) {
        if (isStateRune(node.callee) && atModuleLevel(context, node)) context.report({ node, messageId: "state" });
        if (isEffectRoot(node.callee) && atModuleLevel(context, node)) context.report({ node, messageId: "root" });
      },
      VariableDeclarator(node) {
        if (node.id.type === "Identifier" && atModuleLevel(context, node)) declared.set(node.id.name, node.init);
      },
      ExportNamedDeclaration(node) {
        for (const declarator of node.declaration?.declarations ?? []) reportExport(declarator, declarator.init);
        if (!node.source) exported.push(...node.specifiers.map((s) => ({ node: s, name: s.local.name })));
      },
      ExportDefaultDeclaration(node) {
        if (node.declaration.type === "Identifier") exported.push({ node, name: node.declaration.name });
        else reportExport(node, node.declaration);
      },
      "Program:exit"() {
        for (const { node, name } of exported) reportExport(node, declared.get(name));
      },
    };
  },
};
