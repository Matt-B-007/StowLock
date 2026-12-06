# SPDX-License-Identifier: GPL-3.0-or-later
require "minitest/autorun"
require "calc"

class CalcTest < Minitest::Test
  def test_adds
    assert_equal 5, Calc.add(2, 3)
  end
end
