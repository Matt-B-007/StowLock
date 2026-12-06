// SPDX-License-Identifier: GPL-3.0-or-later
using Sample;
using Xunit;

public class CalcTests
{
    [Fact]
    public void Adds() => Assert.Equal(5, Calc.Add(2, 3));
}
