"""python3 blue.py > src/blue.rs (numpy): a tile of 64 x 64 thresholds without low frequencies, by void and cluster (R. Ulichney, 1993). Made here: no licence but ours."""
import numpy as np

N, SIGMA, SEED = 64, 1.5, 1

d = np.minimum(np.arange(N), N - np.arange(N)) ** 2
KERNEL = np.fft.rfft2(np.exp(-(d[:, None] + d[None]) / (2 * SIGMA**2)))


def full(on):
    return np.fft.irfft2(np.fft.rfft2(on.astype(float)) * KERNEL, (N, N))


def tightest(on):
    return np.unravel_index(np.where(on, full(on), -np.inf).argmax(), on.shape)


def emptiest(on):
    return np.unravel_index(np.where(on, np.inf, full(on)).argmin(), on.shape)


def main():
    first = np.zeros(N * N, bool)
    first[np.random.default_rng(SEED).choice(N * N, N * N // 10, replace=False)] = True
    first = first.reshape(N, N)
    while True:
        a = tightest(first)
        first[a] = False
        b = emptiest(first)
        first[b] = True
        if a == b:
            break
    rank = np.zeros((N, N), int)
    on = first.copy()
    for r in range(int(first.sum()) - 1, -1, -1):
        at = tightest(on)
        on[at] = False
        rank[at] = r
    on = first.copy()
    for r in range(int(first.sum()), N * N):
        at = emptiest(on)
        on[at] = True
        rank[at] = r
    print("//! Made by ../blue.py: 64 x 64 thresholds, each value 16 times, two digits each")
    print()
    print('pub const HEX: &[u8; 8192] = b"\\')
    for row in rank * 256 // (N * N):
        print("    " + "".join(f"{v:02x}" for v in row) + "\\")
    print('    ";')


main()
