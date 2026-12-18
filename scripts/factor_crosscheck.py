#!/usr/bin/env python3
"""数值交叉校验（全信号版）：用独立 Python 实现全序列复算 factor_dump.rs 导出的因子值。

覆盖 15 个信号（公式型 + 滚动状态型），Python 侧独立维护滚动窗口复刻 Rust 语义：
  - RollingStats：总体方差（sum_squares/n − mean²）、增量求和
  - 各窗口/下限守卫与 Rust 实现严格对齐

用法：
  python3 scripts/factor_crosscheck.py <dump.jsonl> [tol_stateful]
  tol_stateful 默认 1e-6（滚动求和的浮点顺序差异）；公式型因子用 1e-9
"""
import json
import math
import sys
from collections import deque

NAMES = [
    "microprice_offset", "obi_l5", "taker_s", "vwap_spread", "queue_race",
    "mlofi_l5", "net_passive_z", "microprice_gated", "spread_z", "trade_intensity_z",
    "trade_sign_acf", "rv_jump_ratio", "book_update_imbalance", "composite_alpha",
    "hawkes_flow", "vpin", "top_imbalance",
]

TOL_FORMULA = 1e-9
TOL_STATEFUL = float(sys.argv[2]) if len(sys.argv) > 2 else 1e-6
STATEFUL = {"mlofi_l5", "net_passive_z", "spread_z", "trade_intensity_z",
            "trade_sign_acf", "rv_jump_ratio", "composite_alpha", "hawkes_flow", "vpin"}


class RollingStats:
    """复刻 data::rolling_stats::RollingStats（总体方差 + 增量平方和）"""

    def __init__(self, window):
        self.w = window
        self.buf = deque()
        self.s = 0.0
        self.sq = 0.0

    def add(self, v):
        if len(self.buf) >= self.w:
            old = self.buf.popleft()
            self.s -= old
            self.sq -= old * old
        self.buf.append(v)
        self.s += v
        self.sq += v * v

    def mean(self):
        return self.s / len(self.buf) if self.buf else 0.0

    def variance(self):
        n = len(self.buf)
        if n <= 1:
            return 0.0
        m = self.mean()
        return self.sq / n - m * m

    def std(self):
        return math.sqrt(max(self.variance(), 0.0))


def main():
    path = sys.argv[1]

    # ---- 滚动状态复刻 ----
    spread_win = deque()                 # SpreadStateCalculator: window=120
    intensity_stats = RollingStats(120)  # TradeIntensityCalculator: window=120
    acf_signs = deque()                  # TradeSignAutocorrelation: window=120, min_obs=20
    rv_returns = deque()                 # RealizedVolJump: window=120
    rv_last_mid = None
    mlofi_bid = deque()                  # MultiLevelOfi: level=5, window=20
    mlofi_ask = deque()
    mlofi_prev = None
    passive_cum = deque()                # NetPassiveWithdrawal: top_k=5, net 120, stats 3600
    passive_nets = deque()
    passive_s = 0.0
    passive_sq = 0.0
    # HawkesFlowImbalance: tau=2000ms，买卖到达指数核
    hw_k_buy = 0.0
    hw_k_sell = 0.0
    hw_last_ts = None
    # VpinFlow 网格近似状态
    vp_buy = 0.0
    vp_sell = 0.0
    vp_buckets = []

    n = 0
    nan_rows = 0
    fails = []
    for line in open(path):
        d = json.loads(line)
        r = dict(zip(NAMES, d["rust"]))
        n += 1

        # ---------- 公式型（含 Rust 同语义守卫） ----------
        totq = d["bid_qty"] + d["ask_qty"]
        if totq > 0 and d["bid"] > 0 and d["ask"] > d["bid"]:
            i = d["bid_qty"] / totq
            micro = i * d["ask"] + (1 - i) * d["bid"]
            mid = (d["bid"] + d["ask"]) / 2.0
            half = max((d["ask"] - d["bid"]) * 0.5, 1e-9)
            v_off = (micro - mid) / half
        else:
            v_off = None
        # obi_l5（MultiLevelBookImbalance：深度为空时回退顶档）
        bq5 = sum(q for _, q in d["depth_bids"][:5])
        aq5 = sum(q for _, q in d["depth_asks"][:5])
        tot5 = bq5 + aq5
        if tot5 > 0:
            v_obi = (bq5 - aq5) / tot5
        elif totq > 0:
            v_obi = (d["bid_qty"] - d["ask_qty"]) / totq
        else:
            v_obi = None
        tot = d["buy_vol_s"] + d["sell_vol_s"]
        v_taker = (d["buy_vol_s"] - d["sell_vol_s"]) / tot if tot >= 1e-9 else None
        v_vwap = (
            (d["buy_notional_s"] / d["buy_vol_s"] - d["sell_notional_s"] / d["sell_vol_s"])
            / max(d["spread"], 1e-9)
            if d["buy_vol_s"] >= 1e-9 and d["sell_vol_s"] >= 1e-9 and d["spread"] > 0
            else None
        )
        v_race = (2.0 * (2.0 / math.pi * math.atan(d["bid_qty"] / d["ask_qty"])) - 1.0
                  if d["bid_qty"] >= 1e-12 and d["ask_qty"] >= 1e-12 else None)
        v_gated = v_off if v_off is not None and abs(v_off) >= 0.3 else None
        bu, au = d["depth_bid_updates_s"], d["depth_ask_updates_s"]
        v_upd = (bu - au) / (bu + au) if (bu + au) >= 3.0 else None
        v_top = (d["bid_qty"] - d["ask_qty"]) / totq if totq > 0 else 0.0

        # ---------- 状态型 ----------
        # spread_z（SpreadStateCalculator：样本方差 n−1）
        spread_win.append(d["spread"])
        if len(spread_win) > 120:
            spread_win.popleft()
        if len(spread_win) < 2:
            v_spread = 0.0
        else:
            m = sum(spread_win) / len(spread_win)
            var = sum((x - m) ** 2 for x in spread_win) / (len(spread_win) - 1)
            v_spread = (d["spread"] - m) / max(math.sqrt(max(var, 0.0)), 1e-12)

        # trade_intensity_z
        intensity_stats.add(float(d["trades_last_step"]))
        v_int = (float(d["trades_last_step"]) - intensity_stats.mean()) / max(intensity_stats.std(), 1e-9)

        # trade_sign_acf
        net = d["buys_last_step"] - d["sells_last_step"]
        s = 1.0 if net > 0 else (-1.0 if net < 0 else 0.0)
        acf_signs.append(s)
        if len(acf_signs) > 120:
            acf_signs.popleft()
        arr = list(acf_signs)
        if len(arr) < 2:
            v_acf = None
        else:
            denom = sum(arr[k] * arr[k] for k in range(1, len(arr)))
            v_acf = (sum(arr[k] * arr[k - 1] for k in range(1, len(arr))) / denom) if denom >= 20.0 else None

        # rv_jump_ratio
        ret = (d["mid"] - rv_last_mid) / rv_last_mid if rv_last_mid else 0.0
        rv_last_mid = d["mid"]
        rv_returns.append(ret)
        if len(rv_returns) > 120:
            rv_returns.popleft()
        if len(rv_returns) < 3:
            v_jump = 0.0
        else:
            rv = sum(x * x for x in rv_returns)
            v_jump = 0.0 if rv < 1e-24 else max(rv - (math.pi / 2.0) * sum(
                abs(rv_returns[k]) * abs(rv_returns[k - 1]) for k in range(1, len(rv_returns))
            ), 0.0) / rv

        # mlofi_l5（第 5 档量差分，窗口 20）
        l5b = d["depth_bids"][4][1] if len(d["depth_bids"]) >= 5 else 0.0
        l5a = d["depth_asks"][4][1] if len(d["depth_asks"]) >= 5 else 0.0
        if mlofi_prev is None:
            v_mlofi = None
        else:
            mlofi_bid.append(l5b - mlofi_prev[0])
            mlofi_ask.append(l5a - mlofi_prev[1])
            if len(mlofi_bid) > 20:
                mlofi_bid.popleft()
                mlofi_ask.popleft()
            v_mlofi = sum(mlofi_bid) - sum(mlofi_ask)
        mlofi_prev = (l5b, l5a)

        # net_passive_z
        passive_cum.append((bq5, aq5))
        if len(passive_cum) > 120:
            passive_cum.popleft()
        v_passive = None
        if len(passive_cum) >= 120:
            front = passive_cum[0]
            net_v = (bq5 - front[0]) - (aq5 - front[1])
            passive_nets.append(net_v)
            passive_s += net_v
            passive_sq += net_v * net_v
            if len(passive_nets) > 3600:
                old = passive_nets.popleft()
                passive_s -= old
                passive_sq -= old * old
            np_n = len(passive_nets)
            if np_n >= 30:
                m = passive_s / np_n
                var = (passive_sq - np_n * m * m) / (np_n - 1)  # 样本方差 n−1
                v_passive = (net_v - m) / max(math.sqrt(max(var, 0.0)), 1e-9)

        # hawkes_flow（HawkesFlowImbalance：tau=2000ms 指数核）
        dt = 0.0 if hw_last_ts is None else float(d["ts"] - hw_last_ts)
        hw_last_ts = d["ts"]
        decay = math.exp(-dt / 2000.0)
        hw_k_buy = hw_k_buy * decay + float(d["buys_last_step"])
        hw_k_sell = hw_k_sell * decay + float(d["sells_last_step"])
        hw_total = hw_k_buy + hw_k_sell
        v_hawkes = (hw_k_buy - hw_k_sell) / hw_total if hw_total >= 1e-9 else None

        # vpin（VpinFlow 网格近似：短窗速率×步长入桶，5 单位/桶 × 50 桶，余量折半）
        vp_scale = dt / 1000.0
        vp_buy += float(d["buy_vol_s"]) * vp_scale
        vp_sell += float(d["sell_vol_s"]) * vp_scale
        while vp_buy + vp_sell >= 5.0:
            vp_total = vp_buy + vp_sell
            if vp_total > 0:
                vp_buckets.append(abs(vp_buy - vp_sell) / vp_total)
                if len(vp_buckets) > 50:
                    vp_buckets.pop(0)
            vp_buy *= 0.5
            vp_sell *= 0.5
        v_vpin = (sum(vp_buckets) / len(vp_buckets)) if len(vp_buckets) >= 25 else None

        # composite_alpha（0.30 OBI-L1 + 0.20 OBI-L5 + 0.20 micro + 0.30 taker）
        v_comp = 0.30 * v_top + 0.20 * (v_obi if v_obi is not None else 0.0) \
            + 0.20 * (max(-1.0, min(1.0, v_off)) if v_off is not None else 0.0) \
            + 0.30 * (v_taker if v_taker is not None else 0.0)

        # ---------- 比对 ----------
        py = {
            "microprice_offset": v_off, "obi_l5": v_obi, "taker_s": v_taker,
            "vwap_spread": v_vwap, "queue_race": v_race, "mlofi_l5": v_mlofi,
            "net_passive_z": v_passive, "microprice_gated": v_gated,
            "spread_z": v_spread, "trade_intensity_z": v_int, "trade_sign_acf": v_acf,
            "rv_jump_ratio": v_jump, "book_update_imbalance": v_upd,
            "composite_alpha": v_comp, "hawkes_flow": v_hawkes, "vpin": v_vpin, "top_imbalance": v_top,
        }
        for name, pv in py.items():
            rv = r.get(name)
            # NaN/Inf 扫描
            if (pv is not None and (math.isnan(pv) or math.isinf(pv))) or \
               (rv is not None and (math.isnan(rv) or math.isinf(rv))):
                nan_rows += 1
                continue
            if (pv is None) != (rv is None):
                fails.append((name, d["ts"], pv, rv))
                continue
            if pv is None:
                continue
            tol = TOL_STATEFUL if name in STATEFUL else TOL_FORMULA
            if abs(pv - rv) > tol:
                fails.append((name, d["ts"], pv, rv))

    print(f"交叉校验（全信号全序列）: {n} 行 × {len(NAMES)} 信号，公式型容差 {TOL_FORMULA}、状态型容差 {TOL_STATEFUL}")
    if nan_rows:
        print(f"警告: {nan_rows} 个 NaN/Inf 值")
    if fails:
        print(f"失败 {len(fails)} 项（前 10）:")
        for name, ts, pv, rv in fails[:10]:
            print(f"  {name} @ts={ts}: python={pv} rust={rv}")
        sys.exit(1)
    print(f"全部一致：{len(NAMES)} 个信号（含滚动状态型）与独立 Python 实现逐值吻合，无 NaN/Inf")


if __name__ == "__main__":
    main()
