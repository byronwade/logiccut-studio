"""Validate the production checklist and render its self-contained review.
The canonical source is docs/Feature-tracker.md. The HTML is a view only.
"""
import argparse
from collections import Counter
from html import escape
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
CHECKLIST = ROOT / 'docs' / 'Feature-tracker.md'
RANGES = CHECKLIST.with_name('Feature-ranges.txt')
BASELINE = {area: int(n) for area,n in (rule.split('=') for rule in RANGES.read_text().split())}
ITEM = re.compile(r'- \[([ x])\] \*\*([A-Z]+-\d{2,})\*\* · (P[0-3]) · (Checked|Partial|Planned|In progress) · (.+)')
DETAIL = re.compile(r'  - \*\*(Verify|Evidence|Scope|Notes)\*\* (.+)')


def parse(source):
    groups = {}
    rows = {}
    item = None
    heading = None
    for line_no, line in enumerate(source.splitlines(), 1):
        if line.startswith('## '):
            item = None
            heading = line[3:]
        elif line.startswith('- ['):
            match = ITEM.fullmatch(line)
            if not match:
                raise ValueError(f'Line {line_no} has an invalid task')
            mark, key, priority, status, title = match.groups()
            if key in rows or (mark == 'x') != (status == 'Checked'):
                raise ValueError(f'{key} has a duplicate ID or inconsistent check mark')
            area = key.split('-')[0]
            if not heading or groups.setdefault(area, heading) != heading:
                raise ValueError(f'{key} has an inconsistent group')
            item = rows[key] = dict(area=area, priority=priority, status=status, title=title)
        elif line.startswith('  - '):
            match = DETAIL.fullmatch(line)
            if not match or item is None or match[1] in item:
                raise ValueError(f'Line {line_no} has a malformed detail')
            item[match[1]] = match[2].strip()
    missing = [f'{area}-{i:02d}' for area, count in BASELINE.items()
               for i in range(1, count + 1) if f'{area}-{i:02d}' not in rows]
    if missing:
        raise ValueError(f'Missing items {missing}')
    for key, row in rows.items():
        if not row.get('Verify') or row['status'] in ('Checked', 'Partial') and not row.get('Evidence'):
            raise ValueError(f'{key} needs a test and evidence of any claimed progress')
    return groups, rows


def render(source):
    groups, rows = parse(source)
    counts = Counter(item['status'] for item in rows.values())
    builds = source.split('## Current builds\n', 1)[1].split('\n## ', 1)[0].strip()
    body = []
    options = ['<option value="">All areas</option>']
    for area, heading in groups.items():
        options.append(f'<option value="{area}">{escape(heading)}</option>')
        group = []
        for key, entry in rows.items():
            if entry['area'] != area:
                continue
            title, priority, status = [escape(entry[k]) for k in ('title', 'priority', 'status')]
            detail = ''.join(f'<p><b>{label}</b>{escape(entry[label])}</p>'
                             for label in ('Scope', 'Verify', 'Evidence', 'Notes') if label in entry)
            group.append(f'<tr id="{key}" data-area="{area}" data-state="{status}" data-priority="{priority}">'
                         f'<td><details><summary><code>{key}</code><strong>{title}</strong>'
                         f'<small>{priority}</small><span>{status}</span></summary>{detail}</details></td></tr>')
        body.append(f'<tbody><tr class="area"><th scope="rowgroup">{escape(heading)}</th></tr>'
                    + ''.join(group) + '</tbody>')
    totals = f'{len(rows)-counts["Checked"]} open · {counts["Checked"]} checked · {len(rows)} total'
    return """<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>LogicCut Studio · Production checklist</title>
<style>
*{box-sizing:border-box}body{margin:0;background:#181818;color:#f1f1ef;font:15px/1.48 "Segoe UI",system-ui,sans-serif;color-scheme:dark}
main{margin:auto;width:min(1060px,94%);padding:38px 0 80px}header,footer{display:flex;gap:10px;font-weight:600;align-items:center;flex-wrap:wrap}
header svg{color:#f3b679}h1{margin:34px 0 10px;font-size:clamp(28px,4vw,40px);line-height:1.2;letter-spacing:-1.5px;font-weight:620}
p{color:#bfbfbd;max-width:82ch;margin:0 0 14px}header div{font-weight:420;margin-left:auto;color:#c8c8c5;font-variant-numeric:tabular-nums}
.filters{position:sticky;top:0;display:flex;align-items:center;gap:8px;flex-wrap:wrap;background:#181818f5;padding:14px 0;backdrop-filter:blur(15px);border-bottom:1px solid #424242;z-index:1}
input,select,button{font:inherit;font-size:14px;background:#232323;color:inherit;border:1px solid #464646;padding:8px 12px;border-radius:8px}
input{min-width:120px;flex:1}button{border-color:transparent;cursor:pointer}button:hover{background:#373737}:focus-visible{outline:2px solid #fbbe87;outline-offset:1px}output{min-width:72px;text-align:right;color:#bfc0c0;font-variant-numeric:tabular-nums}
table{width:100%;border-collapse:collapse;font-size:14px;text-align:left;table-layout:fixed}
tr:not(.area):hover,details[open]{background:#222}th{font-size:18px;letter-spacing:-.4px;padding:28px 0 10px}td{padding:0;border-bottom:1px solid #303030;vertical-align:top}
summary{display:grid;grid-template-columns:10px 90px minmax(0,1fr) 40px 106px;align-items:center;padding:14px 10px;gap:14px;cursor:pointer}
summary::-webkit-details-marker{display:none}summary:before{content:"";width:6px;height:6px;border:solid #aaa;border-width:1.5px 1.5px 0 0;transform:rotate(45deg)}[open] summary:before{transform:rotate(135deg)}
strong{font-weight:530;overflow-wrap:anywhere}details p{margin:0;padding:0 20px 15px 34px;display:grid;grid-template-columns:90px minmax(0,1fr);gap:14px;max-width:98ch;overflow-wrap:anywhere}
b{color:#efefee;font-weight:530}code,small{color:#b0b0af;font-size:12px}span{color:#c2c2c0}span:before{content:'';display:inline-block;width:7px;height:7px;border-radius:50%;margin-right:8px;background:currentColor}
[data-state=Checked] span{color:#98d4b3}[data-state=Partial] span{color:#eabb83}[data-state="In progress"] span{color:#a8c6ed}
#empty{padding:38px 2px}footer{margin-top:36px;font-size:14px}a{color:#eeb987}select{max-width:25%}tr{scroll-margin-top:166px}
@media(max-width:750px){.filters{gap:6px}input{flex-basis:65%}select{min-width:0;max-width:42%;flex:auto}header div{margin:0;font-size:13px}
summary{grid-template-columns:10px 1fr 36px auto;gap:6px 10px;padding:12px 5px}strong{grid-row:2;grid-column:2/5}span{font-size:13px}details p{display:block;padding:0 16px 15px 25px}b{display:block;margin-bottom:3px}
main{padding-top:16px}output{min-width:auto;font-size:12px}select,input,button{padding:9px 7px;font-size:13px}#priority{max-width:25%}#state{max-width:29%}}
@media print{.filters,button{display:none}body,p,td,details,code,b,small,span{background:white!important;color:black!important}tr{break-inside:avoid}}
</style><main>
<header><svg viewBox="0 0 24 24" width="25" height="25" aria-hidden="true"><path d="M5 4v15h14" fill="none" stroke="white" stroke-width="3"/><path d="m10 13 9-9" stroke="currentColor" stroke-width="3"/></svg>LogicCut Studio<div>""" + totals + """</div></header>
<h1>Production checklist</h1>
<p>Open a row to see its test and evidence. Checked items passed the test listed. Partial items still need work or verification. P0 covers everyday work and release blockers.</p>
<p>""" + escape(builds) + """</p>
<div class="filters"><input type="search" id="query" placeholder="Search features and tests" aria-label="Search"><select id="area" aria-label="Area">""" + ''.join(options) + """</select>
<select id="state" aria-label="Status"><option value="">All states</option><option value="open" selected>Open</option><option>In progress</option><option>Partial</option><option>Planned</option><option>Checked</option></select>
<select id="priority" aria-label="Priority"><option value="">Priority</option><option>P0</option><option>P1</option><option>P2</option><option>P3</option></select>
<button id="reset">Clear</button><button id="expand" aria-pressed="false">Expand</button><output id="count" aria-live="polite"></output></div>
<table aria-label="Features and verification">""" + ''.join(body) + """</table>
<p id="empty" hidden>No matches. Clear filters or try another search.</p>
<footer><a href="https://design.thorbis.com/design.md">Thorbis design</a> · <a href="https://design.thorbis.com/skills/ui">Interface guidance</a></footer></main>
<script>
const $=id=>document.getElementById(id),rows=[...document.querySelectorAll('tr[data-area]')];
const normalize=s=>s.toLowerCase().replace(/[^a-z0-9]+/g,' ').trim();
const index=new Map(rows.map(tr=>[tr,normalize([...tr.querySelectorAll('summary > *,p')].map(x=>x.textContent).join(' '))]));
function draw(){
 const words=normalize($('query').value).split(' '),state=$('state').value;let n=0;
 const code=/^[A-Z]+[- ][0-9]{2,}$/i.test($('query').value.trim())?$('query').value.trim().toUpperCase().replace(' ','-'):null;
 for(const tr of rows){
  tr.hidden=!!(($('area').value&&tr.dataset.area!==$('area').value)||(state==='open'?tr.dataset.state==='Checked':state&&tr.dataset.state!==state)||($('priority').value&&tr.dataset.priority!==$('priority').value)||(code?tr.id!==code:!words.every(w=>index.get(tr).includes(w))));
  if(!tr.hidden)n++
 }
 for(const t of document.querySelectorAll('tbody'))t.hidden=!t.querySelector('[data-area]:not([hidden])');
 $('empty').hidden=n!==0;$('count').value=n+' / '+rows.length
}
function expand(open){for(const d of document.querySelectorAll('details'))d.open=open;$('expand').textContent=open?'Collapse':'Expand';$('expand').setAttribute('aria-pressed',String(open))}
for(const i of document.querySelectorAll('input,select'))i.oninput=()=>{draw();scrollTo(0,0)};
$('reset').onclick=()=>{$('priority').value=$('area').value=$('state').value=$('query').value='';expand(false);draw();scrollTo(0,0)};
$('expand').onclick=()=>expand($('expand').getAttribute('aria-pressed')!=='true');
function reveal(){const row=$(location.hash.slice(1));if(row?.dataset.area){$('reset').click();row.querySelector('details').open=true;row.scrollIntoView()}}
document.addEventListener('keydown',e=>{
 if(e.ctrlKey||e.altKey||e.metaKey)return;
 if(e.key==='/'&&e.target.tagName!=='INPUT'){e.preventDefault();$('query').focus();$('query').select()}
 if(e.key==='Escape'&&e.target===$('query')){e.preventDefault();$('query').value='';draw()}
});
draw();reveal();addEventListener('hashchange',reveal);
</script></html>"""


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('out', type=Path, nargs='?', help='Optional HTML review path')
    parser.add_argument('--copy', type=Path, help='Also copy the verified Markdown checklist')
    parser.add_argument('--check',action='store_true', help='Fail if either supplied review file is missing or stale, without modifying it')
    parser.add_argument('--extend',action='store_true', help='Record new stable IDs after validating the list')
    args = parser.parse_args()
    source = CHECKLIST.read_text(encoding='utf-8')
    page = render(source)
    if args.extend:
        high = dict(BASELINE)
        rows = parse(source)[1]
        for key in rows:
            area,idx=key.split('-')
            high[area]=max(high.get(area,0),int(idx))
        for area,idx in high.items():
            if any(f'{area}-{n:02d}' not in rows for n in range(1,idx+1)):
                raise ValueError(f'Feature range {area} has a gap')
        if high!=BASELINE:
            RANGES.write_text(' '.join(f'{a}={n}' for a,n in high.items())+'\n',encoding='ascii')
    if args.check and not (args.out or args.copy):
        parser.error('Specify a review file to check.')
    if args.out and args.copy and args.out.resolve()==args.copy.resolve():
        parser.error('Choose separate HTML and Markdown files.')
    for path,data in ((args.out,page.encode('utf-8')),(args.copy,CHECKLIST.read_bytes())):
        if not path: continue
        if path.resolve() in (CHECKLIST,RANGES):
            parser.error('Choose a review destination outside the production source.')
        if not args.check:
            temp=path.with_name(path.name+'.writing')
            temp.write_bytes(data)
            temp.replace(path)
        if not path.is_file() or path.read_bytes()!=data:
            raise ValueError(f'Outdated or missing review file {path.name}')
    if CHECKLIST.read_text(encoding='utf-8')!=source:
        raise RuntimeError('The checklist changed during validation. Regenerate the review.')
    print('Production checklist verified.', dict(Counter(v['status'] for v in parse(source)[1].values())))
