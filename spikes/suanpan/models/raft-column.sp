# SPDX-License-Identifier: AGPL-3.0-or-later
# Item 5, raft: a square S4 plate 3000 x 3000 mm, t = 300 mm, on four corner springs (Joint:
# axial 100 kN/mm, horizontal 20 kN/mm); a K column (B31, 3000 mm) stands on the centre node
# shared with the plate. At the column top: N = 500 kN down and a moment of 100 kN*m about +Y.
# Hand (equilibrium and the two planes of symmetry, whatever the plate stiffness): every spring
# carries N/4 = 125 kN; the moment adds +-M/(2a) = +-16.667 kN, so 141.667 kN at x = +1500 and
# 108.333 kN at x = -1500. If the moment did not pass from B31 into S4, the column would turn
# freely and the system would be singular. Plate mesh 6 x 6 S4 of 500 mm.
# The drilling rotation UR3 of S4 has no stiffness when every node turns alike: UR3 of the centre
# node is held (its reaction is zero under this load).
# A Joint gives its nodes no DOF labels (U1, U2, U3); a zero mass (Mass3D, DOFs 1 2 3) labels a
# node that nothing else touches, so fix, cload and mpc can find its DOFs.
material Elastic1D 1 30000
material Elastic1D 2 20000
material Elastic1D 3 100000
material Elastic2D 4 30000 0.2
section Rectangle3D 2 400 400 1
orientation B3DL 2 1 0 0
node 100 -1500 -1500 0
node 101 -1000 -1500 0
node 102 -500 -1500 0
node 103 0 -1500 0
node 104 500 -1500 0
node 105 1000 -1500 0
node 106 1500 -1500 0
node 107 -1500 -1000 0
node 108 -1000 -1000 0
node 109 -500 -1000 0
node 110 0 -1000 0
node 111 500 -1000 0
node 112 1000 -1000 0
node 113 1500 -1000 0
node 114 -1500 -500 0
node 115 -1000 -500 0
node 116 -500 -500 0
node 117 0 -500 0
node 118 500 -500 0
node 119 1000 -500 0
node 120 1500 -500 0
node 121 -1500 0 0
node 122 -1000 0 0
node 123 -500 0 0
node 124 0 0 0
node 125 500 0 0
node 126 1000 0 0
node 127 1500 0 0
node 128 -1500 500 0
node 129 -1000 500 0
node 130 -500 500 0
node 131 0 500 0
node 132 500 500 0
node 133 1000 500 0
node 134 1500 500 0
node 135 -1500 1000 0
node 136 -1000 1000 0
node 137 -500 1000 0
node 138 0 1000 0
node 139 500 1000 0
node 140 1000 1000 0
node 141 1500 1000 0
node 142 -1500 1500 0
node 143 -1000 1500 0
node 144 -500 1500 0
node 145 0 1500 0
node 146 500 1500 0
node 147 1000 1500 0
node 148 1500 1500 0
element S4 1 100 101 108 107 4 300
element S4 2 101 102 109 108 4 300
element S4 3 102 103 110 109 4 300
element S4 4 103 104 111 110 4 300
element S4 5 104 105 112 111 4 300
element S4 6 105 106 113 112 4 300
element S4 7 107 108 115 114 4 300
element S4 8 108 109 116 115 4 300
element S4 9 109 110 117 116 4 300
element S4 10 110 111 118 117 4 300
element S4 11 111 112 119 118 4 300
element S4 12 112 113 120 119 4 300
element S4 13 114 115 122 121 4 300
element S4 14 115 116 123 122 4 300
element S4 15 116 117 124 123 4 300
element S4 16 117 118 125 124 4 300
element S4 17 118 119 126 125 4 300
element S4 18 119 120 127 126 4 300
element S4 19 121 122 129 128 4 300
element S4 20 122 123 130 129 4 300
element S4 21 123 124 131 130 4 300
element S4 22 124 125 132 131 4 300
element S4 23 125 126 133 132 4 300
element S4 24 126 127 134 133 4 300
element S4 25 128 129 136 135 4 300
element S4 26 129 130 137 136 4 300
element S4 27 130 131 138 137 4 300
element S4 28 131 132 139 138 4 300
element S4 29 132 133 140 139 4 300
element S4 30 133 134 141 140 4 300
element S4 31 135 136 143 142 4 300
element S4 32 136 137 144 143 4 300
element S4 33 137 138 145 144 4 300
element S4 34 138 139 146 145 4 300
element S4 35 139 140 147 146 4 300
element S4 36 140 141 148 147 4 300
node 201 0 0 750
node 202 0 0 1500
node 203 0 0 2250
node 204 0 0 3000
element B31 101 124 201 2 2
element B31 102 201 202 2 2
element B31 103 202 203 2 2
element B31 104 203 204 2 2
node 301 -1500 -1500 0
element Joint 401 100 301 2 2 3
mass 501 301 0 1 2 3
node 302 1500 -1500 0
element Joint 402 106 302 2 2 3
mass 502 302 0 1 2 3
node 303 1500 1500 0
element Joint 403 148 303 2 2 3
mass 503 303 0 1 2 3
node 304 -1500 1500 0
element Joint 404 142 304 2 2 3
mass 504 304 0 1 2 3
fix 1 P 301 302 303 304
fix 2 UR3 124
cload 1 0 -500000 U3 204
cload 2 0 100000000 UR2 204
plainrecorder 1 Node U 124 204
plainrecorder 2 Element S 401 402 403 404
step static 1 1
set ini_step_size 1
set fixed_step_size true
set linear_system
converger RelIncreDisp 1 1E-10 10 0
analyze ignore-warning
save recorder 1 2
exit
