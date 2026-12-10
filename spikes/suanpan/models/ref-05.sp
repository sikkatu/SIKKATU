# SPDX-License-Identifier: AGPL-3.0-or-later
# ref-05: portal frame. Columns K (400 x 400) h = 3000 mm, beam B, span L = 6000 mm between
# axes, fixed bases; P = 20 kN to the right (+X) at the beam level. Plane XZ (Z up).
# Hand (no axial strain, so 2% tolerance): k = (I_B/L)/(I_K/h) = 0.7324;
# sway P*h^3*(4+6k)/(24*E*I_K*(1+6k)) = 0.547 mm; moment at a fixed base P*h*(1+3k)/(2*(1+6k)) =
# 17.78 kN*m; column moment at the beam P*h*3k/(2*(1+6k)) = 12.22 kN*m; 10.0 kN horizontal
# reaction at each base. Four B31 sub-elements per member.
material Elastic1D 1 30000
section Rectangle3D 1 500 300 1
section Rectangle3D 2 400 400 1
# beams along X: local z = global Z; columns along Z: local z = global X
orientation B3DL 1 0 0 1
orientation B3DL 2 1 0 0
node 1 0 0 0
node 2 0 0 750
node 3 0 0 1500
node 4 0 0 2250
node 5 0 0 3000
node 6 6000 0 0
node 7 6000 0 750
node 8 6000 0 1500
node 9 6000 0 2250
node 10 6000 0 3000
node 11 1500 0 3000
node 12 3000 0 3000
node 13 4500 0 3000
element B31 1 1 2 2 2
element B31 2 2 3 2 2
element B31 3 3 4 2 2
element B31 4 4 5 2 2
element B31 5 6 7 2 2
element B31 6 7 8 2 2
element B31 7 8 9 2 2
element B31 8 9 10 2 2
element B31 9 5 11 1 1
element B31 10 11 12 1 1
element B31 11 12 13 1 1
element B31 12 13 10 1 1
fix 1 E 1 6
fix 2 U2 2 3 4 5 7 8 9 10 11 12 13
fix 3 UR1 2 3 4 5 7 8 9 10 11 12 13
fix 4 UR3 2 3 4 5 7 8 9 10 11 12 13
cload 1 0 20000 U1 5
plainrecorder 1 Node U 5 10
plainrecorder 2 Node RF 1 6
plainrecorder 3 Element S 1 4 5 8
step static 1 1
set ini_step_size 1
set fixed_step_size true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
analyze ignore-warning
save recorder 1 2 3
exit
