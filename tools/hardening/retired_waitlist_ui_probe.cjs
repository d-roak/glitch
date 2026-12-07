const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const [source, tsPath, raw] = process.argv.slice(2);
const { email, verified, sameDevice } = JSON.parse(raw);
const ts = require(tsPath);
const { outputText } = ts.transpileModule(fs.readFileSync(source, "utf8"), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX },
  fileName: "WaitlistFlow.tsx",
});

function lookup(node, type) {
  if (!node || typeof node !== "object") return undefined;
  if (Array.isArray(node)) {
    for (const child of node) {
      const match = lookup(child, type);
      if (match) return match;
    }
  } else {
    if (node.type === type) return node.props;
    return lookup(node.props?.children, type);
  }
  return undefined;
}

function browser(search, storage) {
  const values = [];
  const effects = [];
  const result = {};
  let cursor = 0;
  let mounted = false;
  function jsx(type, props) {
    return { type: typeof type === "string" ? type : type.name, props };
  }
  const modules = {
    react: {
      useState(initial) {
        const index = cursor++;
        if (index >= values.length) values.push(initial);
        return [values[index], (next) => { values[index] = next; }];
      },
      useEffect(effect) {
        if (!mounted) effects.push(effect);
      },
    },
    "react/jsx-runtime": { jsx, jsxs: jsx },
    "@phosphor-icons/react": new Proxy({}, { get: () => function Icon() {} }),
    "./Leaderboard": { Leaderboard: function Leaderboard() {} },
  };
  vm.runInNewContext(outputText, {
    exports: result,
    require(name) {
      assert.ok(Object.hasOwn(modules, name), name);
      return modules[name];
    },
    URLSearchParams,
    window: {
      location: { search, origin: "https://fixture.invalid", pathname: "/" },
      localStorage: {
        getItem: (key) => storage.get(key) ?? null,
        setItem: (key, value) => storage.set(key, value),
      },
    },
    async fetch(path) {
      assert.ok(path === "/api/glitch/v1/waitlist" ||
                path === "/api/glitch/v1/waitlist/verify?uuid=synthetic");
      return { ok: true, json: async () => ({ verified, amount_referred: 0 }) };
    },
  });
  return {
    render() {
      cursor = 0;
      const tree = result.WaitlistFlow();
      mounted = true;
      for (const effect of effects.splice(0)) effect();
      return tree;
    },
  };
}

async function main() {
  const storage = new Map();
  const signup = browser("", storage);
  lookup(signup.render(), "input").onChange({ target: { value: email } });
  await lookup(signup.render(), "form").onSubmit({ preventDefault() {} });
  const result = signup.render();
  const verification = browser("?waiter_uuid=synthetic", sameDevice ? storage : new Map());
  verification.render();
  await new Promise(setImmediate);
  const reopened = verification.render();
  console.log(JSON.stringify({
    verifiedPanel: Boolean(lookup(result, "VerifiedPanel")),
    pendingPanel: Boolean(lookup(result, "PendingVerificationPanel")),
    verificationEmail: lookup(reopened, "Leaderboard").user.email,
  }));
}
main().catch((error) => { console.error(error); process.exitCode = 1; });
