# -*- coding: utf-8 -*-
"""Generate src/i18n_ru.rs and optionally wrap static UI string literals."""
import pathlib
import re
import sys

SCRIPT_DIR = pathlib.Path(__file__).resolve().parent
ROOT = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else SCRIPT_DIR.parents[1]
L10N = pathlib.Path(sys.argv[2]) if len(sys.argv) > 2 else SCRIPT_DIR


def lit(value):
    return '"' + value.replace('\\', '\\\\').replace('"', '\\"').replace('\n', '\\n').replace('\t', '\\t') + '"'


def load():
    mapping = {}
    for path in sorted(L10N.glob('*.tsv')):
        for number, line in enumerate(path.read_text(encoding='utf-8').splitlines(), 1):
            if not line.strip() or line.lstrip().startswith('#'):
                continue
            parts = line.split('\t')
            if len(parts) != 3:
                raise SystemExit(f'{path.name}:{number}: expected 3 TAB-separated fields, got {len(parts)}')
            key, english, russian = parts
            if key in mapping:
                raise SystemExit(f'duplicate key {key}')
            if not russian:
                raise SystemExit(f'empty translation for {key}')
            mapping[key] = (english, russian)
    return mapping


def generate(mapping):
    keys = sorted(mapping)
    for key, (english, russian) in mapping.items():
        if not english:
            raise SystemExit(f'empty English text for {key}')
        if english.count('{}') != russian.count('{}'):
            raise SystemExit(f'placeholder count mismatch for {key}')
    ru_lines = [
        '// Сгенерировано из словаря l10n/*.tsv; правьте словарь и пересобирайте файл.',
        '#[allow(dead_code)]',
        'pub const ALL_KEYS: &[&str] = &[',
    ]
    ru_lines += [f'    {lit(k)},' for k in keys]
    ru_lines += ['];', '', 'pub fn translation_ru(key: &str) -> Option<&\'static str> {', '    Some(match key {']
    for key in keys:
        ru_lines.append(f'        {lit(key)} => {lit(mapping[key][1])},')
    ru_lines += ['        _ => return None,', '    })', '}', '']
    destination_ru = ROOT / 'src' / 'i18n_ru.rs'
    destination_ru.write_text('\n'.join(ru_lines), encoding='utf-8', newline='\n')

    en_lines = [
        '// Generated from l10n/*.tsv; edit the dictionary and regenerate this file.',
        "#[allow(dead_code)]",
        "pub fn translation_en(key: &str) -> Option<&'static str> {",
        '    Some(match key {',
    ]
    for key in keys:
        en_lines.append(f'        {lit(key)} => {lit(mapping[key][0])},')
    en_lines += ['        _ => return None,', '    })', '}', '']
    destination_en = ROOT / 'src' / 'i18n_en.rs'
    destination_en.write_text('\n'.join(en_lines), encoding='utf-8', newline='\n')
    print(f'dictionary keys: {len(keys)} -> {destination_ru}, {destination_en}')


def unescape(raw):
    out = []
    i = 0
    while i < len(raw):
        c = raw[i]
        if c == '\\' and i + 1 < len(raw):
            nxt = raw[i + 1]
            if nxt == 'n':
                out.append('\n')
            elif nxt == 't':
                out.append('\t')
            elif nxt == '"':
                out.append('"')
            elif nxt == '\\':
                out.append('\\')
            else:
                out.append('\\' + nxt)
            i += 2
            continue
        out.append(c)
        i += 1
    return ''.join(out)


def split_tests(text):
    matches = list(re.finditer(r'\n#\[cfg\(test\)\]\s*\nmod\s+\w+\s*\{', text))
    if matches:
        cut = matches[-1].start()
        return text[:cut], text[cut:]
    return text, ''


def apply_files(files, mapping):
    by_english = {}
    for key, (english, _) in mapping.items():
        if not english or '{' in english or '}' in english or '\n' in english or '\t' in english:
            continue
        by_english.setdefault(english, key)
    pattern = re.compile(r'"((?:[^"\\]|\\.)*)"')
    used = set()
    for file in files:
        path = pathlib.Path(file)
        text = path.read_text(encoding='utf-8')
        prefix, suffix = split_tests(text)
        count = 0

        def replace(match):
            nonlocal count
            raw = match.group(1)
            if '{' in raw or '}' in raw:
                return match.group(0)
            decoded = unescape(raw)
            key = by_english.get(decoded)
            if key is None:
                return match.group(0)
            # Do not touch literals that are part of a key lookup or attribute.
            before = prefix[:match.start()]
            if before.endswith('tr("') or before.endswith('trf("'):
                return match.group(0)
            used.add(decoded)
            count += 1
            return f'crate::i18n::tr({lit(key)})'

        new_prefix = pattern.sub(replace, prefix)
        if count:
            path.write_text(new_prefix + suffix, encoding='utf-8', newline='\n')
        print(f'{path}: replaced {count}')
    unused = sorted(set(by_english) - used)
    print(f'unused static mapping entries: {len(unused)}')
    for item in unused[:40]:
        print('  ', item)


def main():
    mapping = load()
    generate(mapping)
    if '--apply' in sys.argv:
        files = sys.argv[sys.argv.index('--apply') + 1:]
        apply_files(files, mapping)


if __name__ == '__main__':
    main()
