// Running sums over the 256 invocations of a workgroup, as 16 rows of 16. Needs only three
// barriers, where a tree needs sixteen. The includer says what a `Sum` is.
var<workgroup> cells: array<Sum, 256>;
var<workgroup> rows: array<Sum, 16>;

struct Sums {
    before: Sum,
    all: Sum,
}

fn sums(i: u32, own: Sum) -> Sums {
    cells[i] = own;
    workgroupBarrier();
    let row = i / 16u;
    var out = Sums(Sum(), Sum());
    for (var k = row * 16u; k < i; k++) {
        out.before += cells[k];
    }
    if i % 16u == 15u {
        rows[row] = out.before + own;
    }
    workgroupBarrier();
    for (var k = 0u; k < 16u; k++) {
        if k < row {
            out.before += rows[k];
        }
        out.all += rows[k];
    }
    // The next call writes again.
    workgroupBarrier();
    return out;
}
