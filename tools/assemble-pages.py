#!/usr/bin/env python3
"""Assemble the Pages site: the current build at the root, each earlier release
unchanged under versions/<tag>/, a notice on earlier pages and versions.json.

With --preview DIR an earlier release stays at the root with a banner inviting
visitors to the current build, which is served under DIR/. --stable TAG names
that release; without it the newest earlier release stays."""
import argparse
import html
import json
from pathlib import Path
import re
import shutil
import tarfile

TAG = re.compile(r'v\d+\.\d+\.\d+')
ARCHIVE = 'gr1-website.tar.gz'
TOP = 'gr1-website'


def current_version(root):
    text = (root / 'ui/Cargo.toml').read_text()
    return re.search(r'(?m)^version = "([^"]+)"', text).group(1)


def unpack(archive, destination):
    """Extract one release website; every member must sit under gr1-website/."""
    with tarfile.open(archive) as tar:
        members = tar.getmembers()
        for member in members:
            parts = Path(member.name).parts
            if not parts or parts[0] != TOP or '..' in parts or Path(member.name).is_absolute():
                raise SystemExit(f'{archive}: unexpected member {member.name}')
            if not (member.isfile() or member.isdir()):
                raise SystemExit(f'{archive}: {member.name} is not a regular file')
        staging = destination.parent / (destination.name + '.extract')
        tar.extractall(staging, members=members, filter='data')
    (staging / TOP).rename(destination)
    staging.rmdir()


def notice(release, latest):
    name = html.escape(release['name'] or release['tag'])
    return ('<div style="background:#16222b;color:#eef3f6;border-bottom:2px solid #ffa343;'
            'padding:.8rem 1rem;font:16px/1.5 system-ui,sans-serif;text-align:center">'
            f'Earlier release: {name}. '
            f'<a style="color:#4aa3e3" href="{latest}">Go to the current release</a></div>')


def teaser(href):
    """Banner placed on the stable release's page while the current build is a preview."""
    image = html.escape(href + 'images/phoenix.gif')
    logo = html.escape(href + 'images/phoenix-logo.png')
    return ('<div style="background:#05080b;color:#eef3f6;border-bottom:2px solid #4aa3e3;'
            'font:16px/1.5 system-ui,sans-serif"><div style="max-width:1040px;margin:auto;'
            'padding:1rem 2rem;display:flex;flex-wrap:wrap;align-items:center;gap:1rem 1.5rem">'
            f'<a href="{href}" style="flex:0 0 auto;display:flex;gap:1rem;align-items:center;line-height:0">'
            f'<img src="{logo}" alt="GR-1 Phoenix" width="70" height="80" '
            'style="display:block;width:70px;height:80px">'
            f'<img src="{image}" alt="" '
            'width="200" height="80" style="display:block;width:200px;height:80px;object-fit:cover;'
            'border:1px solid #24343f;border-radius:.4rem"></a>'
            '<div style="flex:1 1 18rem"><strong style="color:#62c9fb">New: GR-1 Phoenix preview.</strong> '
            'An alternate firmware with 8 new modules, 53 effects, 4 macros per part and '
            'serial or parallel effect routing. Help test it before release.</div>'
            f'<a href="{href}" style="flex:0 0 auto;background:#4aa3e3;color:#04121d;font-weight:700;'
            'text-decoration:none;padding:.55rem 1rem;border-radius:.45rem">Try Phoenix</a>'
            '</div></div>')


def insert_banner(page, banner, tag):
    source = page.read_text()
    if source.count('<body>') != 1:
        raise SystemExit(f'{tag}: cannot place the banner')
    page.write_text(source.replace('<body>', '<body>' + banner, 1))


def assemble(site, releases, version, output, preview=None, stable=None):
    """site: this build's website; releases: [{tag, name, published, archive}].
    preview: directory for this build when an earlier release keeps the root;
    stable: that release's tag (default: the newest earlier release)."""
    listed = []
    for release in releases:
        if not TAG.fullmatch(release['tag']):
            raise SystemExit(f'unexpected release tag {release["tag"]!r}')
    if preview is not None and not re.fullmatch(r'[a-z][a-z0-9-]*', preview):
        raise SystemExit(f'unexpected preview directory {preview!r}')
    earlier = [r for r in sorted(releases, key=lambda r: [int(n) for n in r['tag'][1:].split('.')],
                                 reverse=True) if r['tag'] != f'v{version}']
    if stable is not None and (not preview or stable not in [r['tag'] for r in earlier]):
        raise SystemExit(f'--stable {stable} needs --preview and an earlier release with that tag')
    current = output
    prefix = ''  # From the current build's directory to the site root.
    latest = '../../../web/'  # From an earlier release's page to the current build.
    if preview and earlier:
        stable = earlier.pop([r['tag'] for r in earlier].index(stable) if stable else 0)
        unpack(stable['archive'], output)
        latest = f'../../../{preview}/web/'
        current = output / preview
        prefix = '../'
        insert_banner(output / 'web/index.html', teaser(f'../{preview}/web/'), stable['tag'])
        listed.append({'tag': stable['tag'], 'name': stable['name'] or stable['tag'],
                       'published': stable['published'][:10], 'path': '../web/'})
    shutil.copytree(site, current)
    for release in earlier:
        tag = release['tag']
        target = output / 'versions' / tag
        target.parent.mkdir(exist_ok=True)
        unpack(release['archive'], target)
        insert_banner(target / 'web/index.html', notice(release, latest), tag)
        listed.append({'tag': tag, 'name': release['name'] or tag,
                       'published': release['published'][:10],
                       'path': f'{prefix}versions/{tag}/web/'})
    listed.sort(key=lambda r: [int(n) for n in r['tag'][1:].split('.')], reverse=True)
    # The current build's page reads ../versions.json and links ../<path>.
    (current / 'versions.json').write_text(json.dumps(listed, indent=1) + '\n')
    return listed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--site', type=Path, required=True, help='this build\'s website')
    parser.add_argument('--releases', type=Path, required=True,
                        help='JSON list from gh release list (tagName, name, publishedAt)')
    parser.add_argument('--downloads', type=Path, required=True,
                        help=f'directory holding <tag>/{ARCHIVE}')
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--preview', help='serve this build under this directory and keep '
                        'an earlier release at the root')
    parser.add_argument('--stable', help='with --preview, the tag of the release kept at the '
                        'root (default: the newest earlier release)')
    args = parser.parse_args()
    releases = []
    for r in json.loads(args.releases.read_text()):
        archive = args.downloads / r['tagName'] / ARCHIVE
        if archive.is_file():
            releases.append({'tag': r['tagName'], 'name': r['name'],
                             'published': r['publishedAt'], 'archive': archive})
        else:
            print(f'{r["tagName"]}: no {ARCHIVE}; not listed')
    root = Path(__file__).resolve().parent.parent
    for r in assemble(args.site, releases, current_version(root), args.output,
                       args.preview, args.stable):
        print(f'{r["tag"]}: {r["path"]}')


if __name__ == '__main__':
    main()
