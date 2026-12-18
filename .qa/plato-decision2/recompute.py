# SPDX-License-Identifier: GPL-3.0-or-later
"""Recompute recorded-call budgets. Success means consistent data, not a passed performance gate."""
from pathlib import Path
import argparse,csv,hashlib,json
p=argparse.ArgumentParser();p.add_argument('evidence',type=Path);p.add_argument('--out',type=Path,required=True);a=p.parse_args()
evidence_raw=a.evidence.read_bytes(); d=json.loads(evidence_raw); a.out.mkdir(parents=True,exist_ok=True)
rows=[]
for c in d['captures']:
    for index,(x,y) in enumerate(zip(c['snapshots'],c['snapshots'][1:]),1):
        wall_ns=(y['wall_ms']-x['wall_ms'])*1_000_000; raw_ns=y['card_raw_ns']-x['card_raw_ns']
        count=y['count']-x['count']; ns=y['total_nanos']-x['total_nanos']
        assert wall_ns>0 and raw_ns>0 and count>=0 and ns>=0
        assert abs(wall_ns-raw_ns)<5_000_000
        assert x['longest_nanos']<=y['longest_nanos'] and y['over_1_ms']==0
        rows.append(dict(capture=c['capture'],interval=index,wall_ns=wall_ns,paired_card_raw_ns=raw_ns,
                         all_view_create_completed_count=count,all_view_create_completed_ns=ns,
                         observed_cost_pct_of_wall=100*ns/wall_ns,observed_cost_pct_of_card_raw=100*ns/raw_ns,
                         longest_completed_lifetime_ns=y['longest_nanos'],eligible_subset_ns=None,destroy_ns=None,
                         classification='recorded_create_component_below_5pct; no whole-lifecycle or isolated-stall claim'))
assert len(d['captures'])==6 and len(rows)==9
assert sum(r['all_view_create_completed_count'] for r in rows)==8317
assert sum(r['all_view_create_completed_ns'] for r in rows)==13737392
with (a.out/'view-costs.csv').open('w',newline='',encoding='utf8') as f:
    w=csv.DictWriter(f,fieldnames=rows[0].keys());w.writeheader();w.writerows(rows)
settings=[]
for r in d['settings']:
    settings.append({'run':r['run'],'kind':'13-PSO gap','window_ns':r['swap_gap_ns'],'all_0x207_ns':r['texture_jobs_sum_ns'],
                     'recorded_direct_cost_pct':100*r['texture_jobs_sum_ns']/r['swap_gap_ns'],'classification':'exclude_this_gap_as_create_cost_basis'})
    settings.append({'run':r['run'],'kind':'real UP to target swap','window_ns':r['up_to_swap_ns'],'all_0x207_ns':r['texture_up_to_swap_sum_ns'],
                     'recorded_direct_cost_pct':100*r['texture_up_to_swap_sum_ns']/r['up_to_swap_ns'],'classification':'unknown_view_eligibility_and_cost; not_content_ready'})
with (a.out/'settings-costs.csv').open('w',newline='',encoding='utf8') as f:
    w=csv.DictWriter(f,fieldnames=settings[0].keys());w.writeheader();w.writerows(settings)
result={'data_consistency_passed':True,'evidence_sha256':hashlib.sha256(evidence_raw).hexdigest(),
        'real_capture_files':6,'snapshots':15,'adjacent_intervals':9,'wall_total_ns':sum(r['wall_ns'] for r in rows),
        'all_recorded_view_creates':8317,'all_recorded_view_create_ns':13737392,
        'max_interval_recorded_create_pct':max(r['observed_cost_pct_of_wall'] for r in rows),
        'min_interval_recorded_create_pct':min(r['observed_cost_pct_of_wall'] for r in rows),
        'aggregate_recorded_create_pct':100*13737392/sum(r['wall_ns'] for r in rows),
        'qualified_for_performance_PR':False,'should_open_PR':False,'should_build_new_candidate':False,
        'prior_native_candidate':'63b351a0ec03573ae1cf2970acf00fa83725012e',
        'candidate_scope':'unchanged original P010 only; no new port or runtime code',
        'why':['No single-change guest A/B or verified content-ready endpoint.',
               'Recorded view creation component in nine real windows is at most 0.305%; eligible portion is a subset.',
               'Settings PSO gaps have less than 3.747% even for every 0x207 job; complete launch eligibility and view cost remain unknown.',
               'No destroy or in-flight boundary data. Do not read missing metrics as zero or exclude all possible workloads.'],
        'execution_kind':'statistics on captured measurements; not a build, GPU test or fresh guest measurement'}
(a.out/'result.json').write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
print(json.dumps(result,ensure_ascii=False,indent=2))
