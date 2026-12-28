function effectName(callee) {
  if (callee.type === "Identifier") return callee.name === "$effect" ? "$effect" : null;
  if (callee.type !== "MemberExpression" || callee.object.type !== "Identifier") return null;
  if (callee.object.name !== "$effect" || callee.property.type !== "Identifier") return null;
  return callee.property.name === "tracking" ? null : `$effect.${callee.property.name}`;
}

export default {
  meta: {
    type: "problem",
    schema: [],
    messages: { effect: "{{name}} is not used here (ADR 0161). Derive the value, or react to an event." },
  },
  create(context) {
    return {
      CallExpression(node) {
        const name = effectName(node.callee);
        if (name) context.report({ node, messageId: "effect", data: { name } });
      },
    };
  },
};
