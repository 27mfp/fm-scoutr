import re, sys, os, json
root = sys.argv[1]
out = {}
for dp, _, fs in os.walk(os.path.join(root, 'crates/fm-mcp/src/game')):
    for f in fs:
        if not f.endswith('.rs') or f == 'tests.rs':
            continue
        p = os.path.join(dp, f)
        src = open(p, encoding='utf-8').read()
        cut = src.find('#[cfg(test)]')
        if cut >= 0:
            src = src[:cut]
        for ln, line in enumerate(src.splitlines(), 1):
            s = line.strip()
            if s.startswith('//') or s.startswith('///'):
                continue
            for m in re.finditer(r'"((?:[^"\\]|\\.)*)"', line):
                t = m.group(1)
                if not t or len(t) > 60 or '{' in t or '\\' in t or '_' in t or '<' in t:
                    continue
                # A slash between words is a label ("Orçamento para transferências/salários");
                # anything else with one is an element path.
                if '/' in t and not re.fullmatch(r"[^/]*[A-Za-zÀ-ú]/[A-Za-zÀ-ú][^/]*", t):
                    continue
                if not re.search(r'[a-zà-ú]', t):
                    continue
                if re.fullmatch(r'[A-Z][a-zA-Z0-9]*[A-Z][a-zA-Z0-9]*', t):   # CamelCase element names
                    continue
                if re.fullmatch(r'[a-z]+(-[a-z0-9]+)+', t):   # uss classes / names like primary-text
                    continue
                rel = os.path.relpath(p, root)
                out.setdefault(t, []).append(f"{rel}:{ln}")
json.dump(out, open(sys.argv[2], 'w'), ensure_ascii=False, indent=0)
print(len(out))
