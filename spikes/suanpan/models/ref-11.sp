# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-11: cantilever with a point mass. Column 300 x 500 mm, h = 3000 mm, fixed base, density 0;
# point mass 2.0 t at the top (mass command, a Mass3D element); the 300 mm side along X.
# Hand: f1 = sqrt(3*E*I/(m*L^3))/(2*pi) with I = 1.125e9 mm^4 (bending along X) = 6.892 Hz;
# f2 with I = 3.125e9 mm^4 (bending along Y) = 11.486 Hz; f3 axial sqrt(E*A/(L*m))/(2*pi) =
# 137.83 Hz; effective mass: mode 1 100% along X, mode 2 100% along Y, mode 3 100% along Z.
# Recorders: Modal (frequencies, participation factors, effective masses, mode shapes),
# ModalForce (K*phi by node and by element), Eigen (eigenvalues). peek eigenvalue prints the log.
material Elastic1D 1 30000
# local z = global X here, so the width (local z) is the 300 mm side along X
section Rectangle3D 3 300 500 1
orientation B3DL 3 1 0 0
node 1 0 0 0
node 2 0 0 750
node 3 0 0 1500
node 4 0 0 2250
node 5 0 0 3000
element B31 1 1 2 3 3
element B31 2 2 3 3 3
element B31 3 3 4 3 3
element B31 4 4 5 3 3
fix 1 E 1
mass 10 5 2.0 1 2 3
hdf5recorder 1 Modal U1 U2 U3
hdf5recorder 2 ModalForce
hdf5recorder 3 Eigen
step frequency 1 3
# full storage, as in suanPan's own frequency examples
set band_mat 0
analyze ignore-warning
peek eigenvalue
save recorder 1 2 3
exit
