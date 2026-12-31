#!/usr/bin/env python3
"""Temporary module for checking that a review run can execute the checkout.

Not used by anything; the pull request that adds it is closed without merging.
"""
from __future__ import annotations


def chunks(items: list[int], size: int) -> list[list[int]]:
    """Split `items` into consecutive lists of at most `size`, keeping every element."""
    return [items[i : i + size] for i in range(0, len(items) - size + 1, size)]
