import js from "@eslint/js";
import svelte from "eslint-plugin-svelte";
import globals from "globals";
import tseslint from "typescript-eslint";
import classCohesion from "./scripts/eslint-rules/class-cohesion.js";
import moduleCohesion from "./scripts/eslint-rules/module-cohesion.js";
import noEffect from "./scripts/eslint-rules/no-effect.js";
import noModuleState from "./scripts/eslint-rules/no-module-state.js";

const hexClass = String.raw`/(^|[\s:])[a-z-]+-\[#[0-9a-fA-F]{3,8}\]/`;
const hexMessage =
  "No hard-coded hex in classes. Use an @theme token from app.css (desktop-ui/agent.md, Rules with consequences).";
const snakeArgMessage =
  "Tauri command args are camelCase in JS; a snake_case key silently binds to None on the Rust side.";

const projectRestrictions = [
  {
    selector: `SvelteAttribute[key.name='class'] SvelteLiteral[value=${hexClass}]`,
    message: hexMessage,
  },
  { selector: `Literal[value=${hexClass}]`, message: hexMessage },
  { selector: `TemplateElement[value.raw=${hexClass}]`, message: hexMessage },
  {
    selector: `CallExpression[callee.name='invoke'] > ObjectExpression.arguments:nth-child(2) > Property > Identifier.key[name=/_/]`,
    message: snakeArgMessage,
  },
  {
    selector: `CallExpression[callee.property.name='cmd'] > ObjectExpression.arguments:nth-child(2) > Property > Identifier.key[name=/_/]`,
    message: snakeArgMessage,
  },
];

const navigatorOnlyCalls = [
  {
    selector: "CallExpression[callee.name=/^(goto|preloadCode)$/]",
    message: "Navigate through the Navigator. goto and preloadCode are called only inside createNavigator (ADR 0161).",
  },
  {
    selector: "Property > Identifier.key[name='invalidateAll']",
    message: "Nothing reruns a load (ADR 0161).",
  },
];

const stateImport = {
  name: "$app/state",
  message: "Only route files read the page (ADR 0161). Take a getter or the Navigator from context.",
};
const navigationImport = {
  name: "$app/navigation",
  message: "Only the root layout imports $app/navigation, to build the Navigator (ADR 0161).",
};
const loadImports = {
  name: "$app/navigation",
  importNames: ["invalidate", "invalidateAll", "refreshAll", "preloadData"],
  message: "Loads and preloads never run code nobody asked for (ADR 0161).",
};

const er = {
  rules: {
    "module-cohesion": moduleCohesion,
    "class-cohesion": classCohesion,
    "no-effect": noEffect,
    "no-module-state": noModuleState,
  },
};

export default tseslint.config(
  {
    ignores: ["node_modules", "dist", "storybook-static", ".tmp", ".svelte-kit"],
  },
  {
    ignores: ["src/lib/protocol/generated/**", "src/lib/types.ts"],
  },
  {
    linterOptions: {
      reportUnusedDisableDirectives: "error",
      reportUnusedInlineConfigs: "error",
    },
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  ...svelte.configs.recommended,
  {
    languageOptions: {
      globals: {
        ...globals.browser,
        ...globals.node,
      },
    },
  },
  {
    files: ["**/*.svelte", "**/*.svelte.ts", "**/*.svelte.js"],
    languageOptions: {
      parserOptions: {
        parser: tseslint.parser,
        extraFileExtensions: [".svelte"],
      },
    },
  },

  {
    rules: {
      // ADR 0038
      "no-undef": "off",

      eqeqeq: ["error", "smart"],
      "array-callback-return": "error",
      "default-case-last": "error",
      "no-alert": "error",
      "no-constructor-return": "error",
      "no-eval": "error",
      "no-implied-eval": "error",
      "no-new-func": "error",
      "no-param-reassign": "error",
      "no-self-compare": "error",
      "no-template-curly-in-string": "error",
      "no-throw-literal": "error",
      "no-unreachable-loop": "error",
      "prefer-promise-reject-errors": "error",
      radix: "error",
      "no-console": ["error", { allow: ["warn", "error", "info", "debug"] }],
      "no-unmodified-loop-condition": "error",

      curly: ["error", "multi-line"],
      "no-else-return": "error",
      "no-lonely-if": "error",
      "no-useless-computed-key": "error",
      "no-useless-concat": "error",
      "no-useless-rename": "error",
      "no-useless-return": "error",
      "no-var": "error",
      "object-shorthand": "error",
      "prefer-object-has-own": "error",
      yoda: "error",

      "@typescript-eslint/no-explicit-any": "error",
      "@typescript-eslint/no-unused-vars": [
        "error",
        {
          argsIgnorePattern: "^_",
          varsIgnorePattern: "^_",
          caughtErrorsIgnorePattern: "^_",
          destructuredArrayIgnorePattern: "^_",
          ignoreRestSiblings: true,
        },
      ],
      // ADR 0038
      "@typescript-eslint/no-unused-expressions": "off",
      "@typescript-eslint/consistent-type-imports": [
        "error",
        { fixStyle: "inline-type-imports", disallowTypeAnnotations: false },
      ],
      "@typescript-eslint/no-import-type-side-effects": "error",
      "@typescript-eslint/no-shadow": "error",
      "@typescript-eslint/no-use-before-define": [
        "error",
        { functions: false, classes: false, variables: true, typedefs: false },
      ],
      "@typescript-eslint/prefer-for-of": "error",

      "svelte/no-at-html-tags": "error",
      "svelte/prefer-svelte-reactivity": "error",
      "svelte/no-unused-svelte-ignore": "error",
      "svelte/require-each-key": "error",
      "svelte/prefer-writable-derived": "error",
      "svelte/no-useless-mustaches": ["error", { ignoreStringEscape: true }],
      "svelte/block-lang": ["error", { script: ["ts"], style: [null, "postcss"] }],
      "svelte/button-has-type": "error",
      "svelte/no-dom-manipulating": "error",
      "svelte/no-extra-reactive-curlies": "error",
      "svelte/no-ignored-unsubscribe": "error",
      "svelte/no-reactive-reassign": "error",
      "svelte/no-svelte-internal": "error",
      "svelte/no-target-blank": "error",
      "svelte/no-unnecessary-state-wrap": "error",
      "svelte/no-useless-children-snippet": "error",
      "svelte/require-store-reactive-access": "error",
      "svelte/require-stores-init": "error",
      "svelte/shorthand-attribute": "error",
      "svelte/shorthand-directive": "error",
      "svelte/valid-compile": "error",

      "no-restricted-syntax": ["error", ...projectRestrictions],
      "no-restricted-imports": ["error", { paths: [stateImport, navigationImport] }],
    },
  },
  {
    files: ["src/routes/**", "src/lib/nav/**"],
    rules: { "no-restricted-syntax": ["error", ...projectRestrictions, ...navigatorOnlyCalls] },
  },
  {
    files: ["src/routes/**"],
    rules: { "no-restricted-imports": ["error", { paths: [navigationImport] }] },
  },
  {
    files: ["src/routes/+layout.svelte"],
    rules: { "no-restricted-imports": ["error", { paths: [loadImports] }] },
  },
  {
    files: ["src/routes/spike/**"],
    rules: {
      "no-restricted-imports": ["error", { paths: [loadImports] }],
      "no-restricted-syntax": ["error", ...projectRestrictions],
    },
  },
  {
    files: ["src/lib/**"],
    rules: {
      // ADR 0038
      "svelte/no-navigation-without-resolve": "off",
      "no-restricted-imports": [
        "error",
        { patterns: [{ group: ["$app", "$app/*"], message: "src/lib imports nothing from SvelteKit (ADR 0161)." }] },
      ],
    },
  },
  {
    files: ["**/*.svelte", "**/*.svelte.ts", "**/*.svelte.js"],
    rules: {
      "prefer-const": "off",
      "svelte/prefer-const": "error",
    },
  },
  {
    files: ["scripts/**", "src/lib/dev/log.ts", "src/lib/arena/log.ts"],
    rules: { "no-console": "off" },
  },
  {
    // ADR 0038
    files: ["src/lib/components/ui/MarkdownText.svelte"],
    rules: { "svelte/no-at-html-tags": "off" },
  },

  {
    plugins: { er },
    rules: {
      "er/module-cohesion": ["warn", { maxGroups: 2, minGroupLines: 60 }],
      "er/class-cohesion": ["warn", { maxGroups: 1, minGroupLines: 40 }],
      complexity: ["warn", 20],
      "max-depth": ["warn", 4],
      "max-nested-callbacks": ["warn", 4],
      "max-params": ["warn", 5],
      "no-nested-ternary": "warn",
      "@typescript-eslint/no-non-null-assertion": "warn",
    },
  },
  {
    files: [
      "src/routes/**",
      "src/lib/nav/**",
      "src/lib/backend/**",
      "src/lib/devlog/**",
      "src/lib/components/repoHome/**",
      "src/lib/repoHome/**",
      "src/lib/diffList/**",
      "src/lib/testing/**",
      "src/lib/stores/{diffNav,diffScroll,diffFileCollapse,expandedLines,referenceHighlight,diffSelection,lineCommits,findingsVisibility}.svelte.ts",
    ],
    rules: {
      "er/no-effect": "error",
      "er/no-module-state": "error",
    },
  },
  {
    files: ["**/*.test.ts", "src/lib/stories/**"],
    rules: {
      "@typescript-eslint/no-non-null-assertion": "off",
      "no-nested-ternary": "off",
      "er/module-cohesion": "off",
      "max-nested-callbacks": "off",
    },
  },
);
