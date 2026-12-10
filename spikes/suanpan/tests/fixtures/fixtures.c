/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* Build and run: gcc -o fixtures fixtures.c $(pkg-config --cflags --libs hdf5) && ./fixtures */
/* Writes HDF5 fixtures with the same libhdf5 calls as suanPan's recorders
   (Toolbox/HDF5Wrapper.cpp at bf64343: H5Fcreate TRUNC with default lists, H5Gcreate2 and
   H5Dcreate2 with H5P_DEFAULT, H5T_NATIVE_DOUBLE, dims {n, 1}). Values follow a fixed rule so
   the tests know them: dataset value k (0-based) = base + k. */
#include <hdf5.h>
#include <stdio.h>
#include <string.h>

static void ds(hid_t loc, const char* name, int n, int m, double base) {
    hsize_t dims[2] = {(hsize_t)n, (hsize_t)m};
    double buf[64];
    for (int k = 0; k < n * m; ++k) buf[k] = base + k;
    hid_t sp = H5Screate_simple(2, dims, NULL);
    hid_t d = H5Dcreate2(loc, name, H5T_NATIVE_DOUBLE, sp, H5P_DEFAULT, H5P_DEFAULT, H5P_DEFAULT);
    H5Dwrite(d, H5T_NATIVE_DOUBLE, H5S_ALL, H5S_ALL, H5P_DEFAULT, buf);
    H5Dclose(d);
    H5Sclose(sp);
}

int main(void) {
    char name[64];
    /* R1-Modal.h5: Frequency, U1..U3, Mode 1..3 with N1..N5 (6 values each) */
    hid_t f = H5Fcreate("R1-Modal.h5", H5F_ACC_TRUNC, H5P_DEFAULT, H5P_DEFAULT);
    hsize_t d3[2] = {3, 1};
    double freq[3] = {6.891906, 11.486510, 137.830120};
    hid_t sp = H5Screate_simple(2, d3, NULL);
    hid_t d = H5Dcreate2(f, "Frequency", H5T_NATIVE_DOUBLE, sp, H5P_DEFAULT, H5P_DEFAULT, H5P_DEFAULT);
    H5Dwrite(d, H5T_NATIVE_DOUBLE, H5S_ALL, H5S_ALL, H5P_DEFAULT, freq);
    H5Dclose(d); H5Sclose(sp);
    const char* dirs[3] = {"U1", "U2", "U3"};
    for (int i = 0; i < 3; ++i) {
        hid_t g = H5Gcreate2(f, dirs[i], H5P_DEFAULT, H5P_DEFAULT, H5P_DEFAULT);
        ds(g, "ParticipationFactor", 3, 1, 10.0 * (i + 1));
        ds(g, "EffectiveMass", 3, 1, 100.0 * (i + 1));
        H5Gclose(g);
    }
    for (int m = 1; m <= 3; ++m) {
        snprintf(name, sizeof name, "Mode %d", m);
        hid_t g = H5Gcreate2(f, name, H5P_DEFAULT, H5P_DEFAULT, H5P_DEFAULT);
        for (int n = 1; n <= 5; ++n) {
            snprintf(name, sizeof name, "N%d", n);
            ds(g, name, 6, 1, 1000.0 * m + 10.0 * n);
        }
        H5Gclose(g);
    }
    H5Fclose(f);

    /* R2-ModalForce.h5: Mode i / Nodes / N1..N5 (6), Elements / E1..E4 (12) */
    f = H5Fcreate("R2-ModalForce.h5", H5F_ACC_TRUNC, H5P_DEFAULT, H5P_DEFAULT);
    for (int m = 1; m <= 3; ++m) {
        snprintf(name, sizeof name, "Mode %d", m);
        hid_t g = H5Gcreate2(f, name, H5P_DEFAULT, H5P_DEFAULT, H5P_DEFAULT);
        hid_t gn = H5Gcreate2(g, "Nodes", H5P_DEFAULT, H5P_DEFAULT, H5P_DEFAULT);
        for (int n = 1; n <= 5; ++n) {
            snprintf(name, sizeof name, "N%d", n);
            ds(gn, name, 6, 1, 2000.0 * m + 10.0 * n);
        }
        H5Gclose(gn);
        hid_t ge = H5Gcreate2(g, "Elements", H5P_DEFAULT, H5P_DEFAULT, H5P_DEFAULT);
        for (int e = 1; e <= 4; ++e) {
            snprintf(name, sizeof name, "E%d", e);
            ds(ge, name, 12, 1, 3000.0 * m + 20.0 * e);
        }
        H5Gclose(ge);
        H5Gclose(g);
    }
    H5Fclose(f);

    /* Eigenvalue.h5: Eigenvalue (3) and Eigenvalue i / N1..N5 as {1, 6} */
    f = H5Fcreate("Eigenvalue.h5", H5F_ACC_TRUNC, H5P_DEFAULT, H5P_DEFAULT);
    double lam[3];
    for (int i = 0; i < 3; ++i) { double w = 2.0 * 3.14159265358979323846 * freq[i]; lam[i] = w * w; }
    sp = H5Screate_simple(2, d3, NULL);
    d = H5Dcreate2(f, "Eigenvalue", H5T_NATIVE_DOUBLE, sp, H5P_DEFAULT, H5P_DEFAULT, H5P_DEFAULT);
    H5Dwrite(d, H5T_NATIVE_DOUBLE, H5S_ALL, H5S_ALL, H5P_DEFAULT, lam);
    H5Dclose(d); H5Sclose(sp);
    for (int m = 1; m <= 3; ++m) {
        snprintf(name, sizeof name, "Eigenvalue %d", m);
        hid_t g = H5Gcreate2(f, name, H5P_DEFAULT, H5P_DEFAULT, H5P_DEFAULT);
        for (int n = 1; n <= 5; ++n) {
            snprintf(name, sizeof name, "N%d", n);
            ds(g, name, 1, 6, 4000.0 * m + 10.0 * n);
        }
        H5Gclose(g);
    }
    H5Fclose(f);
    return 0;
}
