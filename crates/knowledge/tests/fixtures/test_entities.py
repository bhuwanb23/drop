"""Auth token helpers."""

import hashlib

from .session import Session


def make_token(user_id: str) -> str:
    """Create a token."""
    # BODY_MARKER_PY
    return hashlib.sha256(user_id.encode()).hexdigest()


class TokenStore:
    """Stores tokens."""

    def save(self, token: str) -> None:
        # BODY_MARKER_PY_SAVE
        register(token)

    def _cleanup(self) -> None:
        pass


def test_make_token() -> None:
    assert make_token("u1")


def helper() -> None:
    test_make_token()
