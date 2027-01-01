"""Write every unmatched observation as JSON lines, without copying PHP sources."""
from collections import Counter
import json
from pathlib import Path
import subprocess
import sys
import tempfile

# Match common semantic kinds. Keep all other kinds verbatim, tagged by reader.
PAIRS = dict(line.split() for line in """
Stmt_Class Class
Stmt_ClassMethod Method
Stmt_Function Function
Stmt_Enum Enum
Stmt_EnumCase EnumCase
Stmt_Trait Trait
Stmt_Interface Interface
Stmt_Namespace Namespace
Stmt_Expression ExpressionStatement
Stmt_Return Return
Stmt_If If
Stmt_For For
Stmt_Foreach Foreach
Stmt_While While
Stmt_Do DoWhile
Stmt_Switch Switch
Stmt_Break Break
Stmt_Continue Continue
Stmt_Echo Echo
Stmt_TryCatch Try
Stmt_Catch TryCatchClause
Stmt_Finally TryFinallyClause
Stmt_TraitUse TraitUse
Stmt_Property Property
Stmt_ClassConst ClassLikeConstant
Stmt_Const Constant
Stmt_Global Global
Stmt_Declare Declare
Stmt_Unset Unset
Attribute Attribute
AttributeGroup AttributeList
PropertyHook PropertyHook
Param FunctionLikeParameter
Expr_FuncCall FunctionCall
Expr_MethodCall MethodCall
Expr_NullsafeMethodCall NullSafeMethodCall
Expr_StaticCall StaticMethodCall
Expr_PropertyFetch PropertyAccess
Expr_NullsafePropertyFetch NullSafePropertyAccess
Expr_StaticPropertyFetch StaticPropertyAccess
Expr_ClassConstFetch ClassConstantAccess
Expr_Array Array
Expr_ArrayDimFetch ArrayAccess
Expr_Assign Assignment
Expr_Variable Variable
Expr_Closure Closure
Expr_ArrowFunction ArrowFunction
Expr_New Instantiation
Expr_Match Match
Expr_Ternary Conditional
Expr_Throw Throw
Expr_BinaryOp_Pipe Pipe
Scalar_Int LiteralInteger
Scalar_Float LiteralFloat
Scalar_String LiteralString
InterpolatedStringPart LiteralStringPart
""".strip().splitlines())


def observations(data, side):
    rows = Counter()
    for category, start, end, value in data['rows']:
        if category == 'node':
            if side == 'php':
                value = PAIRS.get(value, 'php.' + value)
            elif value not in PAIRS.values():
                value = 'mago.' + value
        rows[category, start, end, value] += 1
    return rows


def compare(files, commands):
    counts = Counter()
    with tempfile.TemporaryFile() as paths:
        paths.write(''.join(f'{path}\n' for path in files).encode())
        paths.seek(0)
        # Separate file descriptions so that both readers start at byte zero.
        with open(f'/proc/self/fd/{paths.fileno()}', 'rb') as other, \
                subprocess.Popen(commands[0], stdin=paths, stdout=subprocess.PIPE) as php, \
                subprocess.Popen(commands[1], stdin=other, stdout=subprocess.PIPE) as mago:
            for file in files:
                left, right = [json.loads(p.stdout.readline()) for p in (php, mago)]
                if 'error' in left or 'error' in right:
                    errors = [item.get('error') for item in (left, right)]
                    counts['both refused' if all(errors) else 'different refusal'] += 1
                    print(json.dumps([str(file), 'errors', *errors]))
                    continue
                counts['accepted'] += 1
                a = observations(left, 'php')
                b = observations(right, 'mago')
                for side, diff in [('php', a-b), ('mago', b-a)]:
                    counts.update({side + '.' + row[0] for row in diff})
                    if diff:
                        print(json.dumps([str(file), side, list(diff.elements())], separators=(',', ':')))
            for child in (php, mago):
                assert child.stdout.read() == b'' and child.wait() == 0
    print(dict(counts), file=sys.stderr)


if __name__ == '__main__':
    folder = Path(__file__).resolve().parent
    files = sorted(path for root in sys.argv[2:] for path in Path(root).rglob('*.php')
                   if path.is_file())
    files.extend(sorted((folder/'probes').glob('*.txt')))
    compare(files, [['php', folder/'nikic.php', sys.argv[1]], [folder/'target/release/mago-study']])
