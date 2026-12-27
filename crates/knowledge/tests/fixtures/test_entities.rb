require "digest"
require_relative "helper"

# Stores tokens.
class TokenStore
  def save(token)
    # BODY_MARKER_RB
    digest(token)
  end

  private

  def cleanup
    save("x")
  end
end

module Auth
  class Session
    def self.current
      new
    end
  end
end

def top_level_helper
  TokenStore.new
end

class TokenStoreTest
  def test_save
    save("abc")
  end
end
