#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Join with explicit column indices: lhs_col in primary, rhs_col in joined table */
int oracle_join_int(int npt_rows, int npt_cols, int* pt_rows,
                    int njt_rows, int njt_cols, int* jt_rows,
                    int lhs_col, int rhs_col,
                    int* out_joined, int out_ncols) {
    int produced = 0;
    int out_n = npt_cols + njt_cols;
    for (int i = 0; i < out_n * npt_rows; i++) out_joined[i] = -1;
    for (int r = 0; r < npt_rows; r++) {
        int pv = pt_rows[r * npt_cols + lhs_col];
        for (int s = 0; s < njt_rows; s++) {
            int jv = jt_rows[s * njt_cols + rhs_col];
            if (pv == jv) {
                int dst = produced * out_n;
                for (int c = 0; c < npt_cols; c++) out_joined[dst + c] = pt_rows[r * npt_cols + c];
                for (int c = 0; c < njt_cols; c++) out_joined[dst + npt_cols + c] = jt_rows[s * njt_cols + c];
                produced++;
            }
        }
    }
    return produced;
}
